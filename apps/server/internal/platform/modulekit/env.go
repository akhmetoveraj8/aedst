package modulekit

import (
	"fmt"
	"log/slog"
	"reflect"
	"slices"

	"github.com/jackc/pgx/v5/pgxpool"
	"github.com/riverqueue/river"

	"github.com/aedst/server/internal/platform/cache"
	"github.com/aedst/server/internal/platform/config"
	"github.com/aedst/server/internal/platform/events"
	"github.com/aedst/server/internal/platform/flags"
	platformjobs "github.com/aedst/server/internal/platform/jobs"
	"github.com/aedst/server/internal/platform/operator"
	"github.com/aedst/server/internal/platform/push"
	"github.com/aedst/server/internal/platform/search"
	sharedtime "github.com/aedst/server/internal/shared/time"
)

// Platform is what the composition root builds once and shares with every unit:
// configuration and the platform components. Units read it through their Env;
// they never construct platform components.
//
// The shared database handles (pools, River client, publisher) are deliberately
// not fields: a unit reaches its data only through Env.Self, which resolves to
// the unit's own database when it has one (AEDST_DATABASE_URL_<UNIT>), so moving
// a unit's data is configuration, never a code change, and a unit cannot name
// another unit's database by a mistyped string.
type Platform struct {
	Config config.Config
	Logger *slog.Logger
	Clock  sharedtime.Clock

	// JobStats is the queue read-model over the shared jobs pool (admin
	// dashboards); it needs no River client, so it exists in Retention too.
	JobStats    platformjobs.Stats
	RateLimiter *cache.RateLimiter
	// Cache is the cache-aside store (cache.NewAside). Nil means no cache: the
	// helper then always loads, which is also what a Dragonfly outage does.
	Cache *cache.Store

	// Search is the engine port (search.Disabled when unconfigured); modules
	// register an index Source on SearchSources from Setup and enqueue syncs with
	// Indexer.EnqueueTx (nil in Retention). Flags evaluates feature flags and
	// returns the caller's default when none is configured.
	Search        search.Engine
	SearchSources *search.Registry
	Indexer       *search.Indexer
	Flags         flags.Flags

	Dispatcher *push.Dispatcher
	WebPushKey string

	// ServiceToken is this process's service identity (AEDST_SERVICE_IDENTITY_*,
	// platform/serviceauth) for calls that have no user behind them, such as an
	// operator command applied to a unit in another process. Nil when not
	// configured. Set by cmd/server before any Remote or Setup hook runs.
	ServiceToken operator.TokenSource

	// Workers and Events exist from Setup on: units register River workers and
	// event consumers on them.
	Workers *river.Workers
	Events  *events.Registry

	operators *operator.Registry

	pool, jobsPool, readPool *pgxpool.Pool
	jobs                     *platformjobs.Client
	publisher                events.Publisher

	services         map[reflect.Type]any
	modulePools      map[string]*pgxpool.Pool
	moduleJobsPools  map[string]*pgxpool.Pool
	moduleJobs       map[string]*platformjobs.Client
	modulePublishers map[string]events.Publisher
	configs          map[string]any
	closers          []func()
}

// Env is what a hook receives: the shared Platform plus the identity of the unit
// the hook belongs to (cmd/server hands each unit Env.For(its name)). The root Env
// that cmd/server builds with NewEnv belongs to no unit.
type Env struct {
	*Platform
	unit string
}

// NewEnv returns the composition root's Env.
func NewEnv(cfg config.Config, logger *slog.Logger, clock sharedtime.Clock) *Env {
	return &Env{Platform: &Platform{Config: cfg, Logger: logger, Clock: clock, operators: operator.NewRegistry()}}
}

// OfferOperatorCommand registers an operator mutation of the unit e belongs to
// (from its Setup, or its Remote hook with an Apply over the network). The
// command's Unit is this unit: it is never typed by hand.
func (e *Env) OfferOperatorCommand(c operator.Command) {
	c.Unit = e.Self().Name()
	e.operators.Register(c)
}

// OperatorCommands is the process's operator-command registry: the auditor
// (admin) installs itself on it and runs invocations through it.
func (p *Platform) OperatorCommands() *operator.Registry { return p.operators }

// For is the view of e that unit's hooks receive: the same Platform, with Self
// resolving to unit. It panics when unit is not registered: that is a wiring bug
// any test run finds, never a runtime condition.
func (e *Env) For(unit string) *Env {
	mustBeRegistered("Env.For", unit)
	return &Env{Platform: e.Platform, unit: unit}
}

// Self is the unit's typed handle to its own data. It panics on the root Env.
func (e *Env) Self() Self {
	if e.unit == "" {
		panic("modulekit: Env.Self on the composition root's Env: only the Env a hook receives (Env.For) belongs to a unit")
	}
	return Self{p: e.Platform, unit: e.unit}
}

// Self resolves a unit's database handles: its own database's when it runs on one
// (AEDST_DATABASE_URL_<UNIT>[_JOBS]), the shared ones otherwise. Methods read the
// Platform when called, so a Retention Purge that keeps a Self sees the River
// client that exists by the time it runs.
type Self struct {
	p    *Platform
	unit string
}

// Name is the unit's registered name.
func (s Self) Name() string { return s.unit }

// Pool serves the unit's requests: anything that writes or reads its own write.
func (s Self) Pool() *pgxpool.Pool {
	if p, ok := s.p.modulePools[s.unit]; ok {
		return p
	}
	return s.p.pool
}

// JobsPool serves the unit's background work: River handlers, event consumers,
// retention purges.
func (s Self) JobsPool() *pgxpool.Pool {
	if p, ok := s.p.moduleJobsPools[s.unit]; ok {
		return p
	}
	return s.p.jobsPool
}

// ReadPool serves reads that tolerate replica lag (projections, lists nobody
// reads their own write from): the unit's own pool when it has its own database,
// otherwise the shared read pool (the primary unless AEDST_DATABASE_READ_URL is
// set). Never use it inside a transaction that writes, or for read-your-writes.
func (s Self) ReadPool() *pgxpool.Pool {
	if p, ok := s.p.modulePools[s.unit]; ok {
		return p
	}
	return s.p.readPool
}

// OwnDatabase reports whether the unit runs on a database of its own.
func (s Self) OwnDatabase() bool {
	_, ok := s.p.modulePools[s.unit]
	return ok
}

// Jobs is the River client of the unit's database: a job inserted in a
// transaction of that database lives in its river_job table and only a client on
// it works the job. Nil in Retention.
func (s Self) Jobs() *platformjobs.Client {
	if c, ok := s.p.moduleJobs[s.unit]; ok {
		return c
	}
	return s.p.jobs
}

// Publisher is the events.Publisher whose deliveries are inserted through Jobs:
// the one to use for a transaction opened on Pool. Nil in Retention.
func (s Self) Publisher() events.Publisher {
	if p, ok := s.p.modulePublishers[s.unit]; ok {
		return p
	}
	return s.p.publisher
}

// SharesDatabaseWith reports whether other's request pool is this unit's: only
// then can one transaction span both (the operator-command path in admin). It
// panics when other is not registered.
func (s Self) SharesDatabaseWith(other string) bool {
	mustBeRegistered("Self.SharesDatabaseWith", other)
	return s.Pool() == (Self{p: s.p, unit: other}).Pool()
}

// SetDatabase installs the shared pools (cmd/server, once). read is api when no
// replica is configured.
func (p *Platform) SetDatabase(api, jobs, read *pgxpool.Pool) {
	p.pool, p.jobsPool, p.readPool = api, jobs, read
}

// SetJobs installs the shared River client and the publisher built on it.
func (p *Platform) SetJobs(c *platformjobs.Client, pub events.Publisher) {
	p.jobs, p.publisher = c, pub
}

// SetModuleJobs registers the River client (and its publisher) of unit's own
// database (cmd/server, once the unit's jobs pool exists).
func (p *Platform) SetModuleJobs(unit string, c *platformjobs.Client, pub events.Publisher) {
	mustBeRegistered("SetModuleJobs", unit)
	if p.moduleJobs == nil {
		p.moduleJobs, p.modulePublishers = map[string]*platformjobs.Client{}, map[string]events.Publisher{}
	}
	p.moduleJobs[unit], p.modulePublishers[unit] = c, pub
}

// SetModulePools registers unit's own pools (cmd/server, from the
// AEDST_DATABASE_URL_<UNIT> overrides). A nil pool keeps the shared one.
func (p *Platform) SetModulePools(unit string, api, jobs *pgxpool.Pool) {
	mustBeRegistered("SetModulePools", unit)
	if p.modulePools == nil {
		p.modulePools, p.moduleJobsPools = map[string]*pgxpool.Pool{}, map[string]*pgxpool.Pool{}
	}
	if api != nil {
		p.modulePools[unit] = api
	}
	if jobs != nil {
		p.moduleJobsPools[unit] = jobs
	}
}

// OnClose registers a cleanup for a resource a unit's Setup opened (a client,
// a library lifecycle). Close runs them in reverse order, like stacked defers.
func (p *Platform) OnClose(f func()) { p.closers = append(p.closers, f) }

// Close runs the registered cleanups.
func (p *Platform) Close() {
	for _, v := range slices.Backward(p.closers) {
		v()
	}
	p.closers = nil
}

// Provide publishes v under the interface type T (an api/ type) for units that
// list this unit in Requires. A second Provide for the same T replaces it.
func Provide[T any](e *Env, v T) {
	if e.services == nil {
		e.services = map[reflect.Type]any{}
	}
	e.services[reflect.TypeFor[T]()] = v
}

// Lookup returns what a required unit provided as T, if it did.
func Lookup[T any](e *Env) (T, bool) {
	v, ok := e.services[reflect.TypeFor[T]()].(T)
	return v, ok
}

// Require is Lookup that fails with a clear startup error.
func Require[T any](e *Env) (T, error) {
	v, ok := Lookup[T](e)
	if !ok {
		return v, fmt.Errorf("modulekit: no module provided %s (add its module to Requires and check its Setup)", reflect.TypeFor[T]())
	}
	return v, nil
}

func mustBeRegistered(op, unit string) {
	mu.Lock()
	_, ok := registry[unit]
	mu.Unlock()
	if !ok {
		panic(fmt.Sprintf("modulekit: %s(%q): no such registered unit (a typo, or its module package is not imported in cmd/server/modules.go)", op, unit))
	}
}
