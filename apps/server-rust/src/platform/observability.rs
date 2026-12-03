//! Logging and OpenTelemetry, the counterpart of `internal/platform/observability`. JSON logs always; traces
//! and metrics are exported over OTLP/HTTP only when `OTEL_EXPORTER_OTLP_ENDPOINT` (or a signal-specific
//! variant) is set, with the standard `OTEL_*` variables read by the SDK itself, like the Go server.
//!
//! **Call [`Telemetry::init`] before the Tokio runtime exists, and [`Telemetry::shutdown`] after it is gone.**
//! The SDK's batch span processor and periodic metric reader run on threads of their own, outside any Tokio
//! runtime, so the exporters use the blocking HTTP client (`reqwest-blocking-client`); an async client there
//! finds no reactor and every export fails. reqwest's blocking client must in turn be built and dropped
//! outside a runtime, which is why `main` builds the runtime itself instead of using `#[tokio::main]`.
//!
//! Trace context: the W3C `traceparent`/`tracestate` propagator is installed globally, so a request's span
//! continues the trace of its caller (the ingress, a client, the Go server in the `hybrid` profile); see
//! `platform::httpserver::observe`.

use opentelemetry::trace::TracerProvider as _;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const SERVICE_NAME: &str = "aedst-server-rust";
const ENDPOINT_VARIABLES: [&str; 3] = [
    "OTEL_EXPORTER_OTLP_ENDPOINT",
    "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
    "OTEL_EXPORTER_OTLP_METRICS_ENDPOINT",
];

/// Keeps the providers alive; call [`Telemetry::shutdown`] to flush on exit.
pub struct Telemetry {
    tracer: Option<SdkTracerProvider>,
    meter: Option<SdkMeterProvider>,
}

impl Telemetry {
    /// Installs the global subscriber. A failure to set up an exporter is logged and the server
    /// runs without it: telemetry must never stop the service.
    #[must_use]
    pub fn init() -> Self {
        opentelemetry::global::set_text_map_propagator(TraceContextPropagator::new());
        let filter =
            EnvFilter::try_from_env("AEDST_LOG_LEVEL").unwrap_or_else(|_| EnvFilter::new("info"));
        let registry = tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().json());

        let exporting = ENDPOINT_VARIABLES
            .iter()
            .any(|key| std::env::var(key).is_ok_and(|v| !v.trim().is_empty()));
        let (tracer, tracer_error) = match exporting.then(build_tracer_provider) {
            Some(Ok(provider)) => (Some(provider), None),
            Some(Err(error)) => (None, Some(error)),
            None => (None, None),
        };
        let (meter, meter_error) = match exporting.then(build_meter_provider) {
            Some(Ok(provider)) => (Some(provider), None),
            Some(Err(error)) => (None, Some(error)),
            None => (None, None),
        };
        match &tracer {
            Some(provider) => {
                opentelemetry::global::set_tracer_provider(provider.clone());
                let layer =
                    tracing_opentelemetry::layer().with_tracer(provider.tracer(SERVICE_NAME));
                registry.with(layer).init();
            }
            None => registry.init(),
        }
        if let Some(provider) = &meter {
            opentelemetry::global::set_meter_provider(provider.clone());
        }
        install_panic_hook();
        if let Some(error) = tracer_error {
            tracing::warn!(%error, "trace export disabled");
        }
        if let Some(error) = meter_error {
            tracing::warn!(%error, "metric export disabled");
        }
        Self { tracer, meter }
    }

    /// Flushes pending spans and metrics. Call it after the Tokio runtime has been dropped (see the module
    /// documentation): the exporters' blocking HTTP client must not be dropped inside a runtime.
    pub fn shutdown(self) {
        if let Some(provider) = self.tracer
            && let Err(error) = provider.shutdown()
        {
            tracing::warn!(%error, "trace flush failed");
        }
        if let Some(provider) = self.meter
            && let Err(error) = provider.shutdown()
        {
            tracing::warn!(%error, "metric flush failed");
        }
    }
}

/// Logs every panic, on any thread or task, as one JSON event with its message and location. The release
/// profile unwinds (no `panic = "abort"`): a request handler's panic is caught by the protection layer and
/// answered as `internal`, and this hook is what leaves the evidence in the log.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let message = info.payload_as_str().unwrap_or("non-text panic payload");
        let location = info.location().map(ToString::to_string).unwrap_or_default();
        tracing::error!(%message, %location, "panic");
    }));
}

fn resource() -> Resource {
    Resource::builder().with_service_name(SERVICE_NAME).build()
}

fn build_tracer_provider() -> Result<SdkTracerProvider, String> {
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .build()
        .map_err(|e| e.to_string())?;
    Ok(SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource())
        .build())
}

fn build_meter_provider() -> Result<SdkMeterProvider, String> {
    let exporter = opentelemetry_otlp::MetricExporter::builder()
        .with_http()
        .build()
        .map_err(|e| e.to_string())?;
    Ok(SdkMeterProvider::builder()
        .with_periodic_exporter(exporter)
        .with_resource(resource())
        .build())
}
