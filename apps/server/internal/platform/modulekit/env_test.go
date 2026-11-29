package modulekit

import (
	"errors"
	"strings"
	"testing"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/aedst/server/internal/platform/config"
	platformjobs "github.com/aedst/server/internal/platform/jobs"
)

func init() {
	Register(Module{Name: "modulekit-test-a"})
	Register(Module{Name: "modulekit-test-b"})
	Register(Module{Name: "modulekit-test-cfg", Config: &testConfig{}})
}

type testConfig struct {
	Limit int    `env:"MODULEKIT_TEST_LIMIT" envDefault:"7"`
	Mode  string `env:"MODULEKIT_TEST_MODE"  envDefault:"safe"`
}

var errBadMode = errors.New("MODULEKIT_TEST_MODE must be safe or fast")

func (c testConfig) Validate(config.Env) error {
	if c.Mode != "safe" && c.Mode != "fast" {
		return errBadMode
	}
	return nil
}

func mustPanic(t *testing.T, what, contains string, f func()) {
	t.Helper()
	defer func() {
		r := recover()
		if r == nil {
			t.Fatalf("%s did not panic", what)
		}
		if msg, _ := r.(string); !strings.Contains(msg, contains) {
			t.Fatalf("%s panicked with %v, want it to mention %q", what, r, contains)
		}
	}()
	f()
}

// A mistyped unit name must never resolve to the shared database: every name a
// unit or cmd/server passes is checked against the registry.
func TestEnv_UnknownUnitNamesFailLoudly(t *testing.T) {
	root := NewEnv(config.Config{}, nil, nil)
	mustPanic(t, "For", "no such registered unit", func() { root.For("modulekit-test-typo") })
	mustPanic(t, "SetModulePools", "no such registered unit", func() { root.SetModulePools("modulekit-test-typo", nil, nil) })
	mustPanic(t, "SetModuleJobs", "no such registered unit", func() { root.SetModuleJobs("modulekit-test-typo", nil, nil) })
	mustPanic(t, "SharesDatabaseWith", "no such registered unit", func() {
		root.For("modulekit-test-a").Self().SharesDatabaseWith("modulekit-test-typo")
	})
	mustPanic(t, "Self on the root Env", "composition root", func() { root.Self() })
}

func TestSelf_ResolvesTheUnitsOwnDatabaseElseTheSharedOne(t *testing.T) {
	root := NewEnv(config.Config{}, nil, nil)
	shared, sharedJobs, read, own := new(pgxpool.Pool), new(pgxpool.Pool), new(pgxpool.Pool), new(pgxpool.Pool)
	root.SetDatabase(shared, sharedJobs, read)
	var sharedClient, ownClient platformjobs.Client
	root.SetJobs(&sharedClient, nil)

	a, b := root.For("modulekit-test-a").Self(), root.For("modulekit-test-b").Self()
	if a.Pool() != shared || a.JobsPool() != sharedJobs || a.ReadPool() != read || a.Jobs() != &sharedClient || a.OwnDatabase() {
		t.Fatal("a unit without its own database uses the shared handles")
	}
	if !a.SharesDatabaseWith("modulekit-test-b") {
		t.Fatal("two units on the shared database share it")
	}

	root.SetModulePools("modulekit-test-b", own, nil)
	root.SetModuleJobs("modulekit-test-b", &ownClient, nil)
	if b.Pool() != own || b.ReadPool() != own || !b.OwnDatabase() || b.Jobs() != &ownClient {
		t.Fatal("a unit on its own database gets its own pool, read pool and River client")
	}
	if b.JobsPool() != sharedJobs {
		t.Fatal("a nil jobs pool keeps the shared one")
	}
	if a.Pool() != shared || a.Jobs() != &sharedClient || a.SharesDatabaseWith("modulekit-test-b") {
		t.Fatal("another unit's own database must not leak into this unit")
	}
	if b.Name() != "modulekit-test-b" {
		t.Fatalf("Name = %q", b.Name())
	}
}

func TestModuleConfigs_ParseValidateAndDefaults(t *testing.T) {
	root := NewEnv(config.Config{}, nil, nil)
	unit := root.For("modulekit-test-cfg")
	if got := ConfigOf[testConfig](unit); got.Limit != 7 || got.Mode != "safe" {
		t.Fatalf("defaults before loading = %+v", got)
	}
	if err := root.LoadModuleConfigs(map[string]string{"MODULEKIT_TEST_LIMIT": "3", "MODULEKIT_TEST_MODE": "fast"}); err != nil {
		t.Fatal(err)
	}
	if got := ConfigOf[testConfig](unit); got.Limit != 3 || got.Mode != "fast" {
		t.Fatalf("loaded = %+v", got)
	}
	err := root.LoadModuleConfigs(map[string]string{"MODULEKIT_TEST_MODE": "reckless"})
	if err == nil || !strings.Contains(err.Error(), "modulekit-test-cfg") || !strings.Contains(err.Error(), "safe or fast") {
		t.Fatalf("an invalid value must fail with the module's name and rule, got %v", err)
	}
	if err := root.LoadModuleConfigs(map[string]string{"MODULEKIT_TEST_LIMIT": "many"}); err == nil {
		t.Fatal("an unparsable value must fail")
	}
	mustPanic(t, "ConfigOf with the wrong type", "declared", func() { ConfigOf[struct{ X int }](unit) })
}

func TestRegister_RejectsBadConfigAndForeignConsumers(t *testing.T) {
	mustPanic(t, "non-pointer Config", "pointer to a struct", func() {
		Register(Module{Name: "modulekit-test-badcfg", Config: testConfig{}})
	})
	mustPanic(t, "foreign consumer", "must start with", func() {
		Register(Module{Name: "modulekit-test-consumer", Consumes: []Consume{{EventType: "x.v1.Y", Consumer: "other.y"}}})
	})
}
