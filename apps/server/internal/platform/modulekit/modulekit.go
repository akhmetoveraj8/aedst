// Package modulekit is the module registry: the one seam between cmd/server
// (the composition root) and the business modules.
//
// Each module declares itself once, from the init() of its own
// internal/modules/<name>/module package, with Register. cmd/server blank-imports
// that package (one line in cmd/server/modules.go) and then only iterates the
// registry: it never names a module's types. A module therefore declares
//
//   - what it needs (Requires: modules that must be set up before it),
//   - how it is built (Setup: services, River workers, event consumers),
//   - what it mounts (Mount: its Connect services, through the one Mounter),
//   - what it keeps bounded (Retention) and what its RPC surface is for the
//     auth/role machinery (Files, Public, Roles).
//
// Modules reach each other only through api/ packages: a module publishes an
// api interface with Provide and another module takes it with Require/Lookup.
// architecturetest fails when a module directory has no registration or is not
// imported by cmd/server, so a module cannot be forgotten.
package modulekit

import (
	"context"
	"fmt"
	"reflect"
	"slices"
	"sort"
	"strings"
	"sync"

	"google.golang.org/protobuf/reflect/protoreflect"

	"github.com/aedst/server/internal/platform/events"
	"github.com/aedst/server/internal/platform/httpserver"
	"github.com/aedst/server/internal/platform/retention"
)

// Module is one registered business module. Only Name is required; every hook
// is optional so a stateless module declares just what it has.
type Module struct {
	// Name is the directory name under internal/modules (architecturetest checks it).
	Name string
	// Requires are modules whose Setup must run first (their Provide calls are
	// then visible). A missing name fails startup.
	Requires []string
	// Files are the protobuf files of the services this module mounts. They feed
	// role-policy validation and "mounted service is known" verification.
	Files []protoreflect.FileDescriptor
	// Public lists procedures ("/pkg.Service/Method") reachable without a token.
	// They are also covered by the unauthenticated per-IP rate limit.
	Public []string
	// Roles is the module's built-in role policy ("/pkg.Service/*": roles), the
	// default overlaid by AEDST_ROLE_POLICY.
	Roles map[string][]string
	// Cacheable marks reads ("/pkg.Service/Method") as conditional GETs with an
	// ETag and a Cache-Control policy (httpserver.ConditionalReadInterceptor).
	// The RPC must be declared idempotency_level = NO_SIDE_EFFECTS; startup fails
	// otherwise. Everything not listed stays "no-store".
	Cacheable map[string]httpserver.CachePolicy
	// Config is the module's own configuration: a pointer to a zero value of a
	// struct whose fields carry caarlos0/env tags (`env:"AEDST_<MODULE>_..."`,
	// `envDefault`). cmd/server parses it from the environment at startup
	// (LoadModuleConfigs) and, when the struct has a Validate(config.Env) error
	// method, validates it there: a bad value fails startup. Hooks read the parsed
	// value with ConfigOf. The type lives in the module (module/config.go), not in
	// internal/platform/config; docs and .env.example are checked against it.
	Config any
	// Features returns the sub-capabilities ("attest.play_integrity") this module
	// advertises to clients from its own configuration (capabilities collects them
	// with ModuleFeatures).
	Features func(env *Env) map[string]bool
	// RateLimits returns the module's built-in per-procedure limits for expensive
	// RPCs (httpserver.ProcedureRateLimitInterceptor), usually read from its own
	// configuration (ConfigOf). AEDST_PROCEDURE_RATE_LIMITS overlays them. A module
	// never rate-limits in its own code.
	RateLimits func(env *Env) map[string]httpserver.ProcedureLimit
	// Retention returns the purge policies of the module's append-only tables. It
	// runs before the River client exists: Self().Jobs() and Self().Publisher() are
	// nil, and a Purge that needs something built in Setup must read it lazily.
	Retention func(env *Env) []retention.Policy
	// Setup builds the module's services and registers its River workers and
	// event consumers (Env.Workers, Env.Events), then publishes what other
	// modules may use with Provide. Every hook receives an Env that belongs to
	// this module: its data is reached through env.Self() (Pool, JobsPool,
	// ReadPool, Jobs, Publisher), never by naming a module.
	Setup func(ctx context.Context, env *Env) error
	// Mount mounts the module's Connect services with Mount (never directly).
	Mount func(env *Env, m *Mounter) error
	// Remote binds the api/ interfaces this unit provides to Connect clients of
	// its network address, for a process that does not host it (see Select). It
	// runs instead of Setup, before any Setup, and calls Provide with the same
	// interface types Setup would. Only a unit whose api/ is network-safe declares
	// one (architecturetest checks the interfaces it provides).
	Remote func(env *Env, target RemoteTarget) error
	// Consumes statically declares every integration event this unit subscribes
	// to: the Subscriptions() of the events.Bindings table its infrastructure/events
	// subscribes with, never a second hand-written list. A process that does not host the unit
	// registers them as remote consumers, so its producers still insert the
	// deliveries the unit's own process works from its queue.
	Consumes []Consume
}

// Consume is one event subscription of a unit. A unit never writes these by
// hand: its infrastructure/events declares one events.Bindings table and the
// module passes bindings.Subscriptions() as Consumes, the same table it
// subscribes with (architecturetest and the startup check enforce it).
type Consume = events.Subscription

var (
	mu       sync.Mutex
	registry = map[string]Module{}
)

// Register adds a module. It panics on a duplicate or empty name: that is a
// programming error found by any test run, not a runtime condition.
func Register(m Module) {
	mu.Lock()
	defer mu.Unlock()
	if m.Name == "" {
		panic("modulekit: module without a name")
	}
	if _, dup := registry[m.Name]; dup {
		panic("modulekit: module registered twice: " + m.Name)
	}
	if m.Config != nil {
		if t := reflect.TypeOf(m.Config); t.Kind() != reflect.Pointer || t.Elem().Kind() != reflect.Struct {
			panic(fmt.Sprintf("modulekit: module %s: Config must be a pointer to a struct, got %T", m.Name, m.Config))
		}
	}
	queueKey := strings.ReplaceAll(m.Name, "/", "_") + "."
	for _, c := range m.Consumes {
		if !strings.HasPrefix(c.Consumer, queueKey) {
			panic(fmt.Sprintf("modulekit: module %s: consumer %q must start with %q (the prefix selects the unit's event queue, events.QueueFor)", m.Name, c.Consumer, queueKey))
		}
	}
	registry[m.Name] = m
}

// Names returns the registered module names, sorted.
func Names() []string {
	mu.Lock()
	defer mu.Unlock()
	names := make([]string, 0, len(registry))
	for n := range registry {
		names = append(names, n)
	}
	sort.Strings(names)
	return names
}

// Ordered returns the registered modules with every module after the modules it
// requires. Independent modules come out in name order, so startup is
// deterministic. It fails on an unknown requirement or a cycle.
func Ordered() ([]Module, error) {
	mu.Lock()
	defer mu.Unlock()
	return order(registry, nil)
}

// order sorts mods after the units they require. external are units that are
// not in mods but are reachable (remote): a requirement on one is satisfied.
func order(mods, external map[string]Module) ([]Module, error) {
	names := make([]string, 0, len(mods))
	for n := range mods {
		names = append(names, n)
	}
	sort.Strings(names)
	for _, n := range names {
		for _, req := range mods[n].Requires {
			if _, ok := external[req]; ok {
				continue
			}
			if _, ok := mods[req]; !ok {
				return nil, fmt.Errorf("modulekit: module %q requires %q, which is not registered (is its module package imported in cmd/server/modules.go?)", n, req)
			}
		}
	}
	out := make([]Module, 0, len(mods))
	done := map[string]bool{}
	for len(out) < len(names) {
		progressed := false
		for _, n := range names {
			if done[n] || slices.ContainsFunc(mods[n].Requires, func(r string) bool {
				_, remote := external[r]
				return !done[r] && !remote
			}) {
				continue
			}
			done[n] = true
			out = append(out, mods[n])
			progressed = true
		}
		if !progressed {
			return nil, fmt.Errorf("modulekit: dependency cycle among modules %v", pending(names, done))
		}
	}
	return out, nil
}

func pending(names []string, done map[string]bool) []string {
	var left []string
	for _, n := range names {
		if !done[n] {
			left = append(left, n)
		}
	}
	return left
}
