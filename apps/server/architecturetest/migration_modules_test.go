package architecturetest

import (
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"testing"
)

// The set of schemas with migrations is derived from the directories under
// migrations/, never hand-listed: scripts/migration-modules.sh prints the apply
// order (platform first, then alphabetical) for the migrate tasks and the
// migration lint, and the Helm migration Job computes the same order inside the
// migrate image. A new module adds migrations/<name>/ and touches no list, so two
// branches that add modules cannot conflict on one. The derived order is only
// safe because no schema references another (platform aside), checked below.

// retiredSchemas keep their migration directory (goose must still apply the
// migration that drops them) but have no queries, so sqlc has no entry for them.
// auth: first-party authentication was removed in ADR-0019.
var retiredSchemas = []string{"auth"}

// legacySequential is the highest goose sequential version (00001, 00002, ...)
// each module had when new migrations switched to goose timestamp versions
// (YYYYMMDDHHMMSS): two branches that both added "the next" sequential number
// collided, two timestamps do not. The map only shrinks; a module not listed (every
// new module) uses timestamps only.
var legacySequential = map[string]int{
	"admin": 4, "appattest": 1, "auth": 4, "integrity": 2, "media": 1,
	"notifications": 1, "platform": 2, "search": 1, "tasks": 1, "webhooks": 1,
}

func migrationDirs(t *testing.T) []string {
	t.Helper()
	entries, err := os.ReadDir(migrationsDir)
	if err != nil {
		t.Fatal(err)
	}
	var dirs []string
	for _, e := range entries {
		if e.IsDir() {
			dirs = append(dirs, e.Name())
		}
	}
	if len(dirs) < 5 {
		t.Fatalf("found %d migration directories, want at least 5: the walk is broken", len(dirs))
	}
	return dirs
}

// migrationOrder is the derived apply order: platform first, the rest sorted.
func migrationOrder(dirs []string) []string {
	rest := slices.DeleteFunc(slices.Clone(dirs), func(d string) bool { return d == "platform" })
	slices.Sort(rest)
	if slices.Contains(dirs, "platform") {
		return append([]string{"platform"}, rest...)
	}
	return rest
}

// handLists are the hand-maintained copies that used to exist; each must stay gone.
var handLists = []struct {
	file, name string
	pattern    *regexp.Regexp
}{
	{"../Taskfile.yml", "Taskfile MODULES / MODULES_REVERSE", regexp.MustCompile(`(?m)^\s*MODULES(_REVERSE)?:`)},
	{"../scripts/lint-migrations.sh", "lint-migrations.sh hard-coded MODULES default", regexp.MustCompile(`MODULES="\$\{MODULES:-[a-z ]+\}"`)},
}

func TestMigrationModuleListsAreDerived(t *testing.T) {
	for _, h := range handLists {
		raw, err := os.ReadFile(h.file)
		if err != nil {
			t.Fatalf("%s: %v", h.name, err)
		}
		if h.pattern.Match(raw) {
			t.Errorf("%s is back in %s: derive the schemas with scripts/migration-modules.sh instead", h.name, h.file)
		}
	}
	for file, want := range map[string]string{
		"../Taskfile.yml":               "scripts/migration-modules.sh",
		"../scripts/lint-migrations.sh": "scripts/migration-modules.sh",
		"../deployments/helm/aedst-server/templates/migration-job.yaml": "ls -1 /migrations",
	} {
		raw, err := os.ReadFile(file)
		if err != nil {
			t.Fatal(err)
		}
		if !strings.Contains(string(raw), want) {
			t.Errorf("%s no longer derives the schema list (%q not found)", file, want)
		}
	}
	// An explicit Helm override is allowed, but the shipped default must be the derived one.
	values, err := os.ReadFile("../deployments/helm/aedst-server/values.yaml")
	if err != nil {
		t.Fatal(err)
	}
	if !regexp.MustCompile(`(?m)^migrations:\n(?: {2}.*\n|\s*\n)*? {2}modules: \[\]`).MatchString(strings.ReplaceAll(string(values), "\r\n", "\n")) {
		t.Error("values.yaml migrations.modules must default to [] (every directory in the migrate image)")
	}
}

// The script and this test agree on the order (run when bash is available).
func TestMigrationOrderScriptMatchesTheDerivedOrder(t *testing.T) {
	bash, err := exec.LookPath("bash")
	if err != nil {
		t.Skip("bash not on PATH")
	}
	want := migrationOrder(migrationDirs(t))
	if want[0] != "platform" {
		t.Fatalf("platform must be applied first, got %v", want)
	}
	for _, args := range [][]string{nil, {"--reverse"}} {
		out, err := exec.CommandContext(t.Context(), bash, append([]string{"../scripts/migration-modules.sh"}, args...)...).Output()
		if err != nil {
			t.Fatalf("migration-modules.sh %v: %v", args, err)
		}
		got := strings.Fields(string(out))
		expected := slices.Clone(want)
		if len(args) > 0 {
			slices.Reverse(expected)
		}
		if !slices.Equal(got, expected) {
			t.Errorf("migration-modules.sh %v = %v, want %v", args, got, expected)
		}
	}
}

func TestEverySchemaHasAnSQLCEntry(t *testing.T) {
	raw, err := os.ReadFile("../sqlc.yaml")
	if err != nil {
		t.Fatal(err)
	}
	for _, p := range sqlcProblems(strings.ReplaceAll(string(raw), "\r\n", "\n"), migrationDirs(t)) {
		t.Error(p)
	}
}

// sqlcSchema matches a block's schema, inline (`- schema: migrations/x`) or as an item of
// a schema list (platform also declares the River tables there).
var sqlcSchema = regexp.MustCompile(`(?m)^\s*(?:- schema:\s*|-\s+)migrations/([a-z0-9_]+)\s*$`)

// sqlcProblems reports schemas without a sqlc block (their queries could not be
// generated) and blocks whose migrations directory does not exist.
func sqlcProblems(sqlc string, dirs []string) []string {
	matches := sqlcSchema.FindAllStringSubmatch(sqlc, -1)
	declared := make([]string, 0, len(matches))
	for _, m := range matches {
		declared = append(declared, m[1])
	}
	var out []string
	for _, d := range dirs {
		if !slices.Contains(retiredSchemas, d) && !slices.Contains(declared, d) {
			out = append(out, "sqlc.yaml has no block with schema migrations/"+d)
		}
	}
	for _, d := range declared {
		if !slices.Contains(dirs, d) {
			out = append(out, "sqlc.yaml declares schema migrations/"+d+", which does not exist")
		}
	}
	// task new:module inserts a block in its alphabetical place, so branches adding
	// different modules edit different lines; that only holds while the file is sorted.
	if !slices.IsSorted(declared) {
		out = append(out, "sqlc.yaml blocks must be sorted by schema name, got "+strings.Join(declared, " "))
	}
	return out
}

var migrationFile = regexp.MustCompile(`^(\d+)_[a-z0-9_]+\.sql$`)

// TestMigrationFilesAreVersioned checks every migration file name. The derived
// apply order also relies on no schema referencing another (platform aside): that
// is TestUnitsOnlyTouchTheirOwnSchema (units_test.go), over migrations and queries.
func TestMigrationFilesAreVersioned(t *testing.T) {
	for _, d := range migrationDirs(t) {
		files, err := filepath.Glob(filepath.Join(migrationsDir, d, "*"))
		if err != nil {
			t.Fatal(err)
		}
		names := make([]string, len(files))
		for i, f := range files {
			names[i] = filepath.Base(f)
		}
		for _, p := range migrationProblems(d, names) {
			t.Error(p)
		}
	}
}

// migrationProblems checks one schema's file names: a goose version that is either
// a legacy sequential number (at most legacySequential[module]) or a 14-digit UTC
// timestamp, and no version used twice.
func migrationProblems(module string, files []string) []string {
	var out []string
	seen := map[int64]string{}
	for _, name := range slices.Sorted(slices.Values(files)) {
		where := "migrations/" + module + "/" + name
		m := migrationFile.FindStringSubmatch(name)
		if m == nil {
			out = append(out, where+": not a goose migration name (<version>_<snake_case>.sql)")
			continue
		}
		version, _ := strconv.ParseInt(m[1], 10, 64)
		switch {
		case len(m[1]) == 14 && validTimestamp(m[1]):
		case len(m[1]) == 5 && version >= 1 && version <= int64(legacySequential[module]):
		case len(m[1]) == 5:
			out = append(out, where+": new migrations use a goose timestamp version (goose -dir migrations/"+module+" create <name> sql), not the next sequential number")
		default:
			out = append(out, where+": version must be a 14-digit UTC timestamp YYYYMMDDHHMMSS (or a legacy 5-digit number)")
		}
		if prev, dup := seen[version]; dup {
			out = append(out, where+": version "+m[1]+" is also used by "+prev)
		}
		seen[version] = name
	}
	return out
}

func validTimestamp(s string) bool {
	n := func(from, to int) int { v, _ := strconv.Atoi(s[from:to]); return v }
	return n(0, 4) >= 2020 && n(4, 6) >= 1 && n(4, 6) <= 12 && n(6, 8) >= 1 && n(6, 8) <= 31 &&
		n(8, 10) <= 23 && n(10, 12) <= 59 && n(12, 14) <= 59
}

// TestMigrationCheckersRejectDrift is the negative self-test of the checkers above.
func TestMigrationCheckersRejectDrift(t *testing.T) {
	if got := migrationOrder([]string{"tasks", "admin", "platform", "auth"}); !slices.Equal(got, []string{"platform", "admin", "auth", "tasks"}) {
		t.Fatalf("migrationOrder = %v", got)
	}
	if got := migrationProblems("zeta", []string{"20261129120000_create_zeta_schema.sql", "20261130080910_add_title.sql"}); len(got) != 0 {
		t.Fatalf("conforming migrations reported: %q", got)
	}
	for name, tc := range map[string]struct {
		files []string
		want  string
	}{
		"sequential in a new module": {[]string{"00001_create.sql"}, "goose timestamp version"},
		"bad timestamp":              {[]string{"20261340120000_x.sql"}, "14-digit UTC timestamp"},
		"odd length":                 {[]string{"2026112912_x.sql"}, "14-digit UTC timestamp"},
		"not a migration":            {[]string{"notes.md"}, "not a goose migration name"},
		"duplicate":                  {[]string{"20261129120000_a.sql", "20261129120000_b.sql"}, "also used by"},
	} {
		got := migrationProblems("zeta", tc.files)
		if len(got) != 1 || !strings.Contains(got[0], tc.want) {
			t.Errorf("%s: got %q, want one problem containing %q", name, got, tc.want)
		}
	}
	// A legacy module keeps its sequential files but cannot add the next one.
	if got := migrationProblems("search", []string{"00001_create.sql", "00002_next.sql"}); len(got) != 1 || !strings.Contains(got[0], "00002") {
		t.Errorf("a new sequential migration in a legacy module must be reported, got %q", got)
	}

	sqlc := "sql:\n  - schema:\n      - migrations/media\n      - sql/media/extra.sql\n  - schema: migrations/tasks\n    queries: sql/tasks\n  - schema: migrations/zghost\n"
	got := strings.Join(sqlcProblems(sqlc, []string{"auth", "media", "platform", "tasks"}), "\n")
	if strings.Count(got, "\n") != 1 || !strings.Contains(got, "migrations/platform") || !strings.Contains(got, "zghost") {
		t.Errorf("sqlcProblems must report exactly the missing platform block and the ghost block (auth is retired, media is a list), got %q", got)
	}
	unsorted := "sql:\n  - schema: migrations/tasks\n  - schema: migrations/media\n"
	if got := sqlcProblems(unsorted, []string{"media", "tasks"}); len(got) != 1 || !strings.Contains(got[0], "sorted") {
		t.Errorf("an unsorted sqlc.yaml must be reported, got %q", got)
	}
}
