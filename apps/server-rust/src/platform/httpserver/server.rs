//! The accept loop. `axum::serve` is not enough for a public listener: it cannot bound how long a client may
//! take to send its request headers (slowloris), cap the number of connections, size the header buffer or ping
//! idle HTTP/2 peers. This module drives hyper's auto connection builder (HTTP/1.1 and HTTP/2, so Connect,
//! gRPC and gRPC-Web all work) itself and shuts down gracefully.
//!
//! Shutdown, in order (the first two are `main`'s): readiness fails, the drain pause passes so the load
//! balancer stops routing here, `stop` fires; then this loop stops accepting and closes the listener, tells
//! every connection to finish its current request (HTTP/1: no keep-alive; HTTP/2: GOAWAY) and waits for them
//! up to [`ServeOptions::grace`]. The same graceful close ends a connection idle for
//! [`ServeOptions::idle_timeout`].
//!
//! Each request carries the connection's [`PeerAddr`] (the per-address rate limits read it).

use std::io;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, mpsc, watch};

use super::limits::PeerAddr;

/// The smallest header buffer hyper accepts.
const MIN_HEADER_BUFFER: usize = 8192;
/// HTTP/2: ping an idle peer this often, and drop it when it does not answer in time.
const H2_KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(30);
const H2_KEEP_ALIVE_TIMEOUT: Duration = Duration::from_secs(10);
/// HTTP/2: concurrent streams per connection (the process-wide cap is `max_in_flight`).
const H2_MAX_CONCURRENT_STREAMS: u32 = 256;
/// Pause after an `accept` error that is not about one bad connection (for example out of file descriptors),
/// so the loop does not spin.
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);
/// The idle check runs this many times per idle timeout.
const IDLE_CHECKS_PER_TIMEOUT: u32 = 4;

/// How the listener behaves.
#[derive(Debug, Clone, Copy)]
pub struct ServeOptions {
    /// A client must send its request headers within this time; also bounds an idle HTTP/1 keep-alive.
    pub read_header_timeout: Duration,
    /// The largest header block accepted, on HTTP/1 (buffer size) and HTTP/2 (`SETTINGS_MAX_HEADER_LIST_SIZE`,
    /// whose default would otherwise be 16 MiB per stream).
    pub max_header_bytes: usize,
    /// The most open connections; `0` is no cap. Beyond it connections wait in the kernel backlog.
    pub max_connections: usize,
    /// A connection with no request in flight for this long is closed gracefully (HTTP/2: GOAWAY), so idle
    /// clients cannot keep connection slots forever (HTTP/2 pings keep a dead peer out, not an idle one).
    /// Zero disables it.
    pub idle_timeout: Duration,
    /// How long open requests get to finish after the listener stops.
    pub grace: Duration,
}

/// Waits until `stop` turns `true` (or its sender is gone).
async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|stopped| *stopped).await;
}

/// What one connection knows about itself: its peer, and whether (since when) it is idle.
struct Connection {
    peer: PeerAddr,
    opened: Instant,
    in_flight: AtomicUsize,
    /// Milliseconds since `opened` at which the last request ended.
    last_done_ms: AtomicU64,
}

impl Connection {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.opened.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn idle_for(&self) -> Duration {
        if self.in_flight.load(Ordering::Acquire) > 0 {
            return Duration::ZERO;
        }
        Duration::from_millis(self.now_ms().saturating_sub(self.last_done_ms.load(Ordering::Acquire)))
    }
}

/// Marks a request as ended however its future ends (answered, timed out, cancelled).
struct InFlight(Arc<Connection>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.last_done_ms.store(self.0.now_ms(), Ordering::Release);
        self.0.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Per connection: hands the peer address to the rate limits and counts requests for the idle timeout.
async fn track(State(connection): State<Arc<Connection>>, mut request: Request, next: Next) -> Response {
    request.extensions_mut().insert(connection.peer);
    connection.in_flight.fetch_add(1, Ordering::AcqRel);
    let _in_flight = InFlight(connection);
    next.run(request).await
}

/// Serves `app` on `listener` until `stop` turns `true`, then drains.
///
/// # Errors
/// Never in practice: accept errors are logged and survived. The signature keeps room for a fatal listener
/// error.
pub async fn serve(
    listener: TcpListener,
    app: axum::Router,
    options: ServeOptions,
    mut stop: watch::Receiver<bool>,
) -> io::Result<()> {
    let mut builder = Builder::new(TokioExecutor::new());
    builder
        .http1()
        .timer(TokioTimer::new())
        .header_read_timeout(options.read_header_timeout)
        .max_buf_size(options.max_header_bytes.max(MIN_HEADER_BUFFER));
    builder
        .http2()
        .timer(TokioTimer::new())
        .keep_alive_interval(H2_KEEP_ALIVE_INTERVAL)
        .keep_alive_timeout(H2_KEEP_ALIVE_TIMEOUT)
        .max_concurrent_streams(H2_MAX_CONCURRENT_STREAMS)
        .max_header_list_size(u32::try_from(options.max_header_bytes).unwrap_or(u32::MAX));

    let connections = Arc::new(Semaphore::new(if options.max_connections == 0 {
        Semaphore::MAX_PERMITS
    } else {
        options.max_connections.min(Semaphore::MAX_PERMITS)
    }));
    // Every connection task holds a sender; `recv` answers `None` once the last one has ended.
    let (open_tx, mut open_rx) = mpsc::channel::<()>(1);

    loop {
        // Take a connection slot before accepting, so that at the cap the kernel queues clients instead of
        // this process accepting sockets it cannot serve.
        let permit = tokio::select! {
            permit = Arc::clone(&connections).acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => break,
            },
            () = stopped(&mut stop) => break,
        };
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = stopped(&mut stop) => break,
        };
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                if !is_connection_error(&error) {
                    tracing::warn!(%error, "accept failed");
                    tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
                }
                continue;
            }
        };
        if let Err(error) = stream.set_nodelay(true) {
            tracing::debug!(%error, "could not set TCP_NODELAY");
        }
        let state = Arc::new(Connection {
            peer: PeerAddr(peer),
            opened: Instant::now(),
            in_flight: AtomicUsize::new(0),
            last_done_ms: AtomicU64::new(0),
        });
        let service = TowerToHyperService::new(app.clone().layer(from_fn_with_state(Arc::clone(&state), track)));
        let connection = builder.serve_connection(TokioIo::new(stream), service).into_owned();
        let (open, mut stop) = (open_tx.clone(), stop.clone());
        let idle_timeout = options.idle_timeout;
        tokio::spawn(async move {
            let (_slot, _open) = (permit, open);
            let mut connection = pin!(connection);
            let period = (idle_timeout / IDLE_CHECKS_PER_TIMEOUT).max(Duration::from_millis(10));
            let mut idle_check = tokio::time::interval(period);
            idle_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut closing = false;
            loop {
                tokio::select! {
                    ended = connection.as_mut() => {
                        if let Err(error) = ended {
                            tracing::debug!(%error, "connection ended with an error");
                        }
                        break;
                    }
                    () = stopped(&mut stop), if !closing => {
                        closing = true; // HTTP/1: no keep-alive; HTTP/2: GOAWAY; open requests finish
                        connection.as_mut().graceful_shutdown();
                    }
                    _ = idle_check.tick(), if !closing && !idle_timeout.is_zero() => {
                        if state.idle_for() >= idle_timeout {
                            closing = true;
                            connection.as_mut().graceful_shutdown();
                        }
                    }
                }
            }
        });
    }

    drop(listener); // refuse new connections from now on
    drop(open_tx);
    tracing::info!(grace = ?options.grace, "listener closed; waiting for open requests");
    if tokio::time::timeout(options.grace, open_rx.recv()).await.is_err() {
        tracing::warn!(grace = ?options.grace, "shutdown deadline reached; dropping the remaining requests");
    }
    Ok(())
}

/// Errors that concern one client's connection, not the listener.
fn is_connection_error(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset | io::ErrorKind::Interrupted
    )
}

#[cfg(test)]
mod tests {
    use axum::Extension;
    use axum::routing::{get, post};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpStream;

    use super::*;

    fn options(read_header_timeout: Duration, max_connections: usize, grace: Duration) -> ServeOptions {
        ServeOptions { read_header_timeout, max_header_bytes: 64 << 10, max_connections, idle_timeout: Duration::from_secs(60), grace }
    }

    async fn start(app: axum::Router, options: ServeOptions) -> (std::net::SocketAddr, watch::Sender<bool>, tokio::task::JoinHandle<io::Result<()>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop_tx, stop_rx) = watch::channel(false);
        let handle = tokio::spawn(serve(listener, app, options, stop_rx));
        (addr, stop_tx, handle)
    }

    #[tokio::test]
    async fn a_client_that_never_finishes_its_headers_is_disconnected() {
        let app = axum::Router::new().route("/", get(|| async { "ok" }));
        let (addr, _stop, _server) = start(app, options(Duration::from_millis(300), 0, Duration::from_secs(1))).await;

        let mut slow = TcpStream::connect(addr).await.unwrap();
        slow.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nX-Slow: ").await.unwrap(); // headers never end
        let mut buffer = [0_u8; 256];
        let outcome = tokio::time::timeout(Duration::from_secs(3), slow.read(&mut buffer)).await;
        match outcome {
            Ok(Ok(0)) => {}                    // closed by the server
            Ok(Ok(_)) => {}                    // or answered with an error status first
            Ok(Err(_)) => {}                   // or reset
            Err(_) => panic!("the server kept a half-sent request open past the header timeout"),
        }
    }

    #[tokio::test]
    async fn http_1_and_http_2_prior_knowledge_are_both_served() {
        let app = axum::Router::new().route("/", get(|| async { "ok" }));
        let (addr, _stop, _server) = start(app, options(Duration::from_secs(5), 0, Duration::from_secs(1))).await;
        let url = format!("http://{addr}/");
        let h1 = reqwest::Client::new().get(&url).send().await.unwrap();
        assert_eq!(h1.version(), reqwest::Version::HTTP_11);
        assert_eq!(h1.text().await.unwrap(), "ok");
        let h2 = reqwest::Client::builder().http2_prior_knowledge().build().unwrap().get(&url).send().await.unwrap();
        assert_eq!(h2.version(), reqwest::Version::HTTP_2, "gRPC needs HTTP/2");
    }

    #[tokio::test]
    async fn shutdown_lets_an_open_request_finish_and_refuses_new_connections() {
        let started = Arc::new(tokio::sync::Notify::new());
        let announce = Arc::clone(&started);
        let app = axum::Router::new().route(
            "/slow",
            post(move || {
                let announce = Arc::clone(&announce);
                async move {
                    announce.notify_one();
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    "finished"
                }
            }),
        );
        let (addr, stop, server) = start(app, options(Duration::from_secs(5), 0, Duration::from_secs(5))).await;
        let url = format!("http://{addr}/slow");
        let in_flight = tokio::spawn(async move { reqwest::Client::new().post(url).send().await.unwrap().text().await.unwrap() });
        started.notified().await;

        stop.send(true).unwrap();
        assert_eq!(in_flight.await.unwrap(), "finished", "the open request completes");
        server.await.unwrap().unwrap();
        assert!(TcpStream::connect(addr).await.is_err(), "the listener is closed after shutdown");
    }

    #[tokio::test]
    async fn the_shutdown_deadline_drops_a_request_that_never_ends() {
        let app = axum::Router::new().route("/hang", get(|| async { std::future::pending::<&'static str>().await }));
        let (addr, stop, server) = start(app, options(Duration::from_secs(5), 0, Duration::from_millis(300))).await;
        let hang = tokio::spawn(async move { reqwest::get(format!("http://{addr}/hang")).await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        stop.send(true).unwrap();
        let finished = tokio::time::timeout(Duration::from_secs(3), server).await;
        assert!(finished.is_ok(), "serve returns once the grace period is over");
        hang.abort();
    }

    #[tokio::test]
    async fn an_idle_connection_is_closed_and_requests_see_their_peer() {
        let app = axum::Router::new().route("/", get(|Extension(peer): Extension<PeerAddr>| async move { peer.0.ip().to_string() }));
        let options = ServeOptions { idle_timeout: Duration::from_millis(200), ..options(Duration::from_secs(5), 0, Duration::from_secs(1)) };
        let (addr, _stop, _server) = start(app, options).await;
        let mut client = TcpStream::connect(addr).await.unwrap();
        client.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
        let mut buffer = [0_u8; 512];
        let read = client.read(&mut buffer).await.unwrap();
        assert!(String::from_utf8_lossy(&buffer[..read]).ends_with("127.0.0.1"), "the handler saw the socket peer");
        let closed = tokio::time::timeout(Duration::from_secs(3), client.read(&mut buffer)).await;
        assert!(matches!(closed, Ok(Ok(0)) | Ok(Err(_))), "the idle keep-alive connection was closed");
    }
}
