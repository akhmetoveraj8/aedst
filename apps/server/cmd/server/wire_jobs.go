package main

import (
	"cmp"
	"context"
	"fmt"
	"log/slog"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"
	"github.com/riverqueue/river"

	"github.com/aedst/server/internal/platform/events"
	"github.com/aedst/server/internal/platform/events/ingest"
	"github.com/aedst/server/internal/platform/idempotency"
	platformjobs "github.com/aedst/server/internal/platform/jobs"
	"github.com/aedst/server/internal/platform/natsbridge"
	"github.com/aedst/server/internal/platform/retention"
	"github.com/aedst/server/internal/platform/search"
	"github.com/aedst/server/internal/platform/serviceauth"
)

// buildJobs wires background jobs (River, see
// docs/content/decisions/0005-river-for-jobs.md).
//
// River runs deferred jobs (reminders, push delivery, media processing,
// cleanup) AND integration events: a producer inserts one River job per
// consumer inside its own transaction (platform/events, ADR-0014), and the
// events worker runs the consumer's handler. Each module registers its workers
// and consumers from its Setup (modulekit); this is the only place the client
// is built. AEDST_JOBS_QUEUES decides which queues THIS process works, so a
// dedicated worker deployment can run only "media" (heavy processing) while
// API replicas run "default".
func (a *app) buildJobs(ctx context.Context) error {
	cfg, env := a.cfg, a.env
	env.Workers = river.NewWorkers()
	// Deployed environments only verify River's schema: it is migrated once per
	// release by the migration Job (river migrate-up), not by every replica at
	// boot. Development and test processes migrate themselves.
	prepare := platformjobs.Migrate
	if cfg.Env.IsDeployed() {
		prepare = platformjobs.Verify
	}
	if err := prepare(ctx, a.jobsPool); err != nil {
		return err
	}
	// The consumer registry is filled by the modules; the single events worker
	// (registered in every process, River validates kinds on insert)
	// dispatches each delivery job to the consumer it names.
	env.Events = events.NewRegistry()
	// Units hosted elsewhere subscribe to events too: catalogue their consumers so
	// a producer here still inserts their deliveries (onto their own queues).
	// A unit with its own database (AEDST_EVENTS_FORWARD) is reached by a forward job.
	if err := a.plan.RegisterConsumers(env.Events, cfg.Events.Forward); err != nil {
		return err
	}
	if err := events.Register(env.Workers, env.Events, a.logger); err != nil {
		return err
	}
	if err := a.registerForwarder(ctx); err != nil {
		return err
	}
	if err := search.Register(env.Workers, env.Search, env.SearchSources); err != nil {
		return err
	}
	if err := platformjobs.RegisterMetrics(a.jobsPool); err != nil {
		return err
	}
	if err := a.buildNATSBridge(ctx); err != nil {
		return err
	}

	retentionJobs, err := retention.Register(env.Workers, a.retentionPolicies(), time.Duration(cfg.Retention.IntervalMinutes)*time.Minute, a.logger)
	if err != nil {
		return err
	}
	a.jobs, err = platformjobs.NewClientWithOptions(a.jobsPool, env.Workers, a.logger,
		platformjobs.Options{
			Queues: a.workedQueues(), PollOnly: cfg.Jobs.PollOnly,
			CompletedRetention:   time.Duration(cfg.Jobs.CompletedRetentionHours) * time.Hour,
			CancelledRetention:   time.Duration(cfg.Jobs.CancelledRetentionHours) * time.Hour,
			DiscardedRetention:   time.Duration(cfg.Jobs.DiscardedRetentionHours) * time.Hour,
			SoftStopTimeout:      platformjobs.SoftStopFor(time.Duration(cfg.HTTP.ShutdownTimeout) * time.Second),
			RescueStuckJobsAfter: platformjobs.RescueAfter(platformjobs.MaxJobTimeout),
		}, retentionJobs...)
	if err != nil {
		return err
	}

	// Integration events (ADR-0014): the publisher inserts one River job per
	// subscribed consumer inside the producer's own transaction (any pool: the
	// insert rides the caller's pgx.Tx); consumers subscribe on the registry
	// and are run by the events worker on the jobs pool.
	env.Indexer = search.NewIndexer(a.jobs, cfg.Search.Enabled())
	env.SetJobs(a.jobs, events.NewRiverPublisher(env.Events, a.jobs, a.clock))
	return a.buildModuleJobs(ctx, prepare)
}

// buildModuleJobs gives every module that runs on its own database its own River
// client (same workers, same worked queues, no periodic jobs: those live on the
// shared client). A job or event delivery inserted in a transaction of that
// database is a row in that database's river_job, and only a client connected to it
// ever works it. The module's River schema must be migrated there (the migration Job).
func (a *app) buildModuleJobs(ctx context.Context, prepare func(context.Context, *pgxpool.Pool) error) error {
	cfg, env := a.cfg, a.env
	for _, m := range a.mods {
		pool := env.For(m.Name).Self().JobsPool()
		if pool == a.jobsPool {
			continue
		}
		if err := prepare(ctx, pool); err != nil {
			return fmt.Errorf("module %s river schema: %w", m.Name, err)
		}
		client, err := platformjobs.NewClientWithOptions(pool, env.Workers, a.logger, platformjobs.Options{
			Queues: a.workedQueues(), PollOnly: cfg.Jobs.PollOnly,
			CompletedRetention:   time.Duration(cfg.Jobs.CompletedRetentionHours) * time.Hour,
			CancelledRetention:   time.Duration(cfg.Jobs.CancelledRetentionHours) * time.Hour,
			DiscardedRetention:   time.Duration(cfg.Jobs.DiscardedRetentionHours) * time.Hour,
			SoftStopTimeout:      platformjobs.SoftStopFor(time.Duration(cfg.HTTP.ShutdownTimeout) * time.Second),
			RescueStuckJobsAfter: platformjobs.RescueAfter(platformjobs.MaxJobTimeout),
		})
		if err != nil {
			return fmt.Errorf("module %s river client: %w", m.Name, err)
		}
		env.SetModuleJobs(m.Name, client, events.NewRiverPublisher(env.Events, client, a.clock))
		a.moduleJobs = append(a.moduleJobs, client)
	}
	return nil
}

// workedQueues is what this process works: AEDST_JOBS_QUEUES plus, when it works
// "default", the event queue (events_<unit>) of every unit it hosts that subscribes
// to events. A media-only worker therefore takes no deliveries, an insert-only
// replica works nothing, and the monolith works every unit's queue as it worked
// the one shared queue before.
func (a *app) workedQueues() map[string]int {
	queues := events.WorkedQueues(a.cfg.Jobs.Queues, a.plan.ConsumingUnits(), cmp.Or(a.cfg.Jobs.EventWorkers, defaultEventWorkers))
	// Forward jobs are worked by the producer's process, next to the default queue.
	if _, works := queues[river.QueueDefault]; works && len(a.cfg.Events.Forward) > 0 {
		if _, set := queues[events.ForwardQueue]; !set {
			queues[events.ForwardQueue] = cmp.Or(a.cfg.Jobs.EventWorkers, defaultEventWorkers)
		}
	}
	return queues
}

// registerForwarder registers the platform.event_forward worker in every process
// (River validates job kinds on insert). With AEDST_EVENTS_FORWARD set it calls the
// consumer services with the service identity; without it the worker refuses every
// job, so a stray forward job fails visibly instead of completing.
func (a *app) registerForwarder(ctx context.Context) error {
	fwd := events.NoForwarder()
	if len(a.cfg.Events.Forward) > 0 {
		c, err := ingest.NewClient(a.cfg.Events.Forward, ingest.TokenSource(serviceauth.New(ctx, a.cfg.ServiceIdentity, nil)))
		if err != nil {
			return err
		}
		fwd = c
	}
	return events.RegisterForward(a.env.Workers, fwd, a.logger)
}

// defaultEventWorkers is AEDST_JOBS_EVENT_WORKERS's default, for a zero Config.
const defaultEventWorkers = 10

// retentionPolicies keeps the append-only tables bounded (one leader-elected
// River periodic job per policy): the platform's own table plus whatever each
// registered module declares. Finished River jobs (event deliveries) are
// cleaned by River itself, see Options.*Retention.
func (a *app) retentionPolicies() []retention.Policy {
	policies := []retention.Policy{{
		Name:      "platform.idempotency_keys",
		Retention: time.Duration(a.cfg.Retention.IdempotencyHours) * time.Hour,
		Purge: func(ctx context.Context, cutoff time.Time, limit int) (int64, error) {
			return idempotency.Purge(ctx, a.jobsPool, cutoff, limit)
		},
	}}
	for _, m := range a.mods {
		if m.Retention != nil {
			policies = append(policies, m.Retention(a.env.For(m.Name))...)
		}
	}
	return policies
}

// buildNATSBridge adds the forward consumer (ADR-0021) when AEDST_NATS_URL is
// set: one River-delivered consumer per allowlisted event type publishes the
// event to JetStream for the realtime gateway. It is optional, never part of
// readiness, and a broker outage only delays deliveries (River retries).
func (a *app) buildNATSBridge(ctx context.Context) error {
	n := a.cfg.NATS
	if n.URL == "" {
		return nil
	}
	b, err := natsbridge.Connect(natsbridge.Config{
		URL: n.URL, Stream: n.Stream, Replicas: n.Replicas, RecipientField: n.RecipientField,
		MaxAge:          time.Duration(n.MaxAgeHours) * time.Hour,
		DuplicateWindow: time.Duration(n.DuplicateWindowSeconds) * time.Second,
	})
	if err != nil {
		return err
	}
	a.onClose(b.Close)
	// Create the stream early so a gateway that starts first finds it; if the
	// broker is not reachable yet, the first forwarded event creates it.
	ensureCtx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	if err := b.EnsureStream(ensureCtx); err != nil {
		a.logger.WarnContext(ensureCtx, "nats: stream not ready at startup; it is created on the first event", slog.Any("error", err))
	}
	b.Subscribe(a.env.Events, n.ForwardTypes)
	return nil
}
