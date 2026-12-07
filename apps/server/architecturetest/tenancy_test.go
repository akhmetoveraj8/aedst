package architecturetest

import (
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
)

// A table that declares tenant_id is tenant-scoped (ADR-0024). Its isolation must not depend on
// every WHERE clause being right, so the migration must turn row-level security on (ENABLE and
// FORCE, which also binds the table owner) and add a policy, and the module's repositories must
// apply the caller's scope (tenancy.Apply / ApplyFromContext) before they query it. A repository
// that forgets the scope sees no rows (fail closed), which tests catch; this gate catches the
// table that was never protected at all.
var (
	createTable = regexp.MustCompile(`(?is)CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?([\w.]+)\s*\((.*?)\n\);`)
	tenantCol   = regexp.MustCompile(`(?im)^\s*tenant_id\s`)
)

type tenantTable struct{ module, table, file string }

func tenantTables(t *testing.T) []tenantTable {
	t.Helper()
	var out []tenantTable
	err := filepath.WalkDir("../migrations", func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || filepath.Ext(path) != ".sql" {
			return err
		}
		src, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		module := filepath.Base(filepath.Dir(path))
		up, _, _ := strings.Cut(string(src), "-- +goose Down")
		for _, m := range createTable.FindAllStringSubmatch(up, -1) {
			if tenantCol.MatchString(m[2]) {
				out = append(out, tenantTable{module: module, table: m[1], file: filepath.ToSlash(path)})
			}
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return out
}

// migrationsText is every Up section of a module's migrations: RLS may be enabled in a later
// migration than the one that created the table.
func migrationsText(t *testing.T, module string) string {
	t.Helper()
	files, err := filepath.Glob(filepath.Join("..", "migrations", module, "*.sql"))
	if err != nil {
		t.Fatal(err)
	}
	var b strings.Builder
	for _, f := range files {
		src, err := os.ReadFile(f)
		if err != nil {
			t.Fatal(err)
		}
		up, _, _ := strings.Cut(string(src), "-- +goose Down")
		b.WriteString(up)
	}
	return b.String()
}

func rlsViolations(table, migrations string) []string {
	q := regexp.QuoteMeta(table)
	need := map[string]*regexp.Regexp{
		"ALTER TABLE " + table + " ENABLE ROW LEVEL SECURITY": regexp.MustCompile(`(?i)ALTER\s+TABLE\s+` + q + `\s+ENABLE\s+ROW\s+LEVEL\s+SECURITY`),
		"ALTER TABLE " + table + " FORCE ROW LEVEL SECURITY":  regexp.MustCompile(`(?i)ALTER\s+TABLE\s+` + q + `\s+FORCE\s+ROW\s+LEVEL\s+SECURITY`),
		"CREATE POLICY ... ON " + table + " using platform.current_tenant_id()": regexp.MustCompile(
			`(?is)CREATE\s+POLICY\s+\w+\s+ON\s+` + q + `\b.*?platform\.current_tenant_id\(\)`),
	}
	var out []string
	for what, re := range need {
		if !re.MatchString(migrations) {
			out = append(out, what)
		}
	}
	return out
}

func TestTenantScopedTablesHaveRowLevelSecurity(t *testing.T) {
	for _, tt := range tenantTables(t) {
		for _, missing := range rlsViolations(tt.table, migrationsText(t, tt.module)) {
			t.Errorf("%s: %s has tenant_id but no %q (ADR-0024 recipe; `task new:module -- NAME=x TENANT=1` stamps it)", tt.file, tt.table, missing)
		}
	}
}

func TestModulesWithTenantTablesApplyTheScope(t *testing.T) {
	seen := map[string]bool{}
	for _, tt := range tenantTables(t) {
		if seen[tt.module] {
			continue
		}
		seen[tt.module] = true
		if !moduleCallsTenancyApply(t, tt.module) {
			t.Errorf("module %s has tenant-scoped table %s but no repository calls tenancy.Apply or tenancy.ApplyFromContext "+
				"(run every query on it in a transaction that applies the scope first)", tt.module, tt.table)
		}
	}
}

func moduleCallsTenancyApply(t *testing.T, module string) bool {
	t.Helper()
	found := false
	root := filepath.Join("..", "internal", "modules", module)
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil || found || d.IsDir() || !strings.HasSuffix(path, ".go") || strings.HasSuffix(path, "_test.go") {
			return err
		}
		src, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		found = strings.Contains(string(src), "tenancy.Apply")
		return nil
	})
	if err != nil && !os.IsNotExist(err) {
		t.Fatal(err)
	}
	return found
}

func TestRLSViolationsSelfTest(t *testing.T) {
	good := `CREATE TABLE b.inv (
    id uuid PRIMARY KEY,
    tenant_id text NOT NULL
);
ALTER TABLE b.inv ENABLE ROW LEVEL SECURITY;
ALTER TABLE b.inv FORCE ROW LEVEL SECURITY;
CREATE POLICY inv_tenant ON b.inv
    USING (tenant_id = platform.current_tenant_id())
    WITH CHECK (tenant_id = platform.current_tenant_id());`
	if got := rlsViolations("b.inv", good); len(got) != 0 {
		t.Fatalf("recipe flagged: %v", got)
	}
	bad := "CREATE TABLE b.inv (\n    id uuid,\n    tenant_id text NOT NULL\n);\nALTER TABLE b.inv ENABLE ROW LEVEL SECURITY;\n"
	if got := rlsViolations("b.inv", bad); len(got) != 2 {
		t.Fatalf("want FORCE and POLICY missing, got %v", got)
	}
	if m := createTable.FindStringSubmatch(good); len(m) < 3 || m[1] != "b.inv" || !tenantCol.MatchString(m[2]) {
		t.Fatalf("createTable did not find the tenant table: %v", m)
	}
}
