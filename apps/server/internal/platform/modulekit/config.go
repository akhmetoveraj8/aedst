package modulekit

import (
	"errors"
	"fmt"
	"maps"
	"reflect"
	"sort"

	"github.com/caarlos0/env/v11"

	"github.com/aedst/server/internal/platform/config"
)

// validatable is a module configuration with cross-field rules. deployment is
// AEDST_ENV, so a rule can refuse a development-only value in staging/production.
type validatable interface {
	Validate(deployment config.Env) error
}

// LoadModuleConfigs parses the Config of every registered module (hosted or not:
// a process validates the whole deployment's configuration, like config.Load)
// from environ, or from the process environment when environ is nil, and runs
// each Validate. All problems are reported together.
func (p *Platform) LoadModuleConfigs(environ map[string]string) error {
	mu.Lock()
	mods := make([]Module, 0, len(registry))
	for _, m := range registry {
		mods = append(mods, m)
	}
	mu.Unlock()
	sort.Slice(mods, func(i, j int) bool { return mods[i].Name < mods[j].Name })

	configs := map[string]any{}
	var errs []error
	for _, m := range mods {
		if m.Config == nil {
			continue
		}
		v, err := parseModuleConfig(m.Config, environ)
		if err == nil {
			if val, ok := v.(validatable); ok {
				err = val.Validate(p.Config.Env)
			}
		}
		if err != nil {
			errs = append(errs, fmt.Errorf("module %s: %w", m.Name, err))
			continue
		}
		configs[m.Name] = v
	}
	if err := errors.Join(errs...); err != nil {
		return fmt.Errorf("modulekit: invalid module configuration: %w", err)
	}
	p.configs = configs
	return nil
}

// parseModuleConfig fills a fresh value of the declared type (proto is a pointer
// to a struct) and returns it as that pointer type.
func parseModuleConfig(proto any, environ map[string]string) (any, error) {
	v := reflect.New(reflect.TypeOf(proto).Elem()).Interface()
	opts := env.Options{}
	if environ != nil {
		opts.Environment = environ
	}
	if err := env.ParseWithOptions(v, opts); err != nil {
		return nil, fmt.Errorf("parse: %w", err)
	}
	return v, nil
}

// ConfigOf returns the parsed configuration of the module e belongs to. T is the
// struct type the module declared in Module.Config (as *T). Before
// LoadModuleConfigs ran (unit tests that build an Env by hand) it returns the
// envDefault values. A type that does not match the declaration panics: a wiring
// bug the module's own tests find.
func ConfigOf[T any](e *Env) T {
	unit := e.Self().Name()
	if v, ok := e.configs[unit]; ok {
		p, ok := v.(*T)
		if !ok {
			panic(fmt.Sprintf("modulekit: ConfigOf[%s] in module %s, which declared %T", reflect.TypeFor[T](), unit, v))
		}
		return *p
	}
	mu.Lock()
	m := registry[unit]
	mu.Unlock()
	if _, ok := m.Config.(*T); !ok {
		panic(fmt.Sprintf("modulekit: ConfigOf[%s] in module %s, which declared Config %T", reflect.TypeFor[T](), unit, m.Config))
	}
	v, err := parseModuleConfig(m.Config, map[string]string{})
	if err != nil {
		panic(fmt.Sprintf("modulekit: module %s: defaults of its Config do not parse: %v", unit, err))
	}
	return *v.(*T) //nolint:forcetypeassert // parseModuleConfig returns the declared pointer type
}

// SetModuleConfig replaces unit's parsed configuration (tests). v must be a
// pointer of the type the module declared.
func (p *Platform) SetModuleConfig(unit string, v any) {
	mustBeRegistered("SetModuleConfig", unit)
	mu.Lock()
	declared := registry[unit].Config
	mu.Unlock()
	if reflect.TypeOf(v) != reflect.TypeOf(declared) {
		panic(fmt.Sprintf("modulekit: SetModuleConfig(%q, %T), but the module declared %T", unit, v, declared))
	}
	if p.configs == nil {
		p.configs = map[string]any{}
	}
	p.configs[unit] = v
}

// ModuleFeatures merges the Features of every registered module, each evaluated
// with its own Env.
func ModuleFeatures(e *Env) map[string]bool {
	out := map[string]bool{}
	for _, name := range Names() {
		mu.Lock()
		m := registry[name]
		mu.Unlock()
		if m.Features == nil {
			continue
		}
		maps.Copy(out, m.Features(e.For(name)))
	}
	return out
}
