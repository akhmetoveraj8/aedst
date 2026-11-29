package architecturetest

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
)

// ownerColumn is what makes a query owner-scoped: its WHERE clause compares one
// of these columns. A query that reads or changes rows by id alone can leak or
// destroy another user's data when an agent wires it into a user-facing path.
var ownerColumn = regexp.MustCompile(`(?i)\b(\w+\.)?(owner_id|user_id|recipient_id|tenant_id)\b`)

// privilegedPrefix names queries that bypass ownership on purpose: operator
// surfaces (Admin*, Operator*), background maintenance (System*) and retention
// (Purge*). Admin* and Operator* may only be called from operator code.
var privilegedPrefix = regexp.MustCompile(`^(Admin|Operator|System|Purge)`)

var operatorOnlyPrefix = regexp.MustCompile(`^(Admin|Operator)[A-Z]`)

// unscopedMarker declares, with a reason, a query that is unscoped by design
// ("-- unscoped: WebhooksService is admin-only (Roles)"), on the lines between
// "-- name:" and the statement.
var unscopedMarker = regexp.MustCompile(`(?m)^--\s*unscoped:\s*\S`)

type sqlQuery struct {
	file, name, header, body string
	line                     int
}

var queryHeader = regexp.MustCompile(`(?m)^-- name: (\w+)`)

func parseQueries(path, src string) []sqlQuery {
	locs := queryHeader.FindAllStringSubmatchIndex(src, -1)
	out := make([]sqlQuery, 0, len(locs))
	for i, loc := range locs {
		end := len(src)
		if i+1 < len(locs) {
			end = locs[i+1][0]
		}
		text := src[loc[0]:end]
		// The header is the run of comment lines; the body is everything else
		// with line comments removed.
		var header, body strings.Builder
		inHeader := true
		for line := range strings.SplitSeq(text, "\n") {
			trimmed := strings.TrimSpace(line)
			if inHeader && (strings.HasPrefix(trimmed, "--") || trimmed == "") {
				header.WriteString(trimmed + "\n")
				continue
			}
			inHeader = false
			code, _, _ := strings.Cut(line, "--")
			body.WriteString(code + "\n")
		}
		out = append(out, sqlQuery{
			file: path, name: src[loc[2]:loc[3]], header: header.String(), body: body.String(),
			line: strings.Count(src[:loc[0]], "\n") + 1,
		})
	}
	return out
}

// unscopedViolation reports a SELECT, UPDATE or DELETE whose WHERE clause names
// no owner column and that is neither privileged by name nor declared unscoped.
// INSERTs are not checked: they create rows, they do not reach other users'.
func unscopedViolation(q sqlQuery) string {
	stmt := strings.ToUpper(strings.TrimSpace(q.body))
	if strings.HasPrefix(stmt, "WITH") && !strings.Contains(stmt, "WHERE") {
		return ""
	}
	reads := slices.ContainsFunc([]string{"SELECT", "UPDATE", "DELETE", "WITH"}, func(kw string) bool { return strings.HasPrefix(stmt, kw) })
	if !reads {
		return "" // INSERTs create rows, they do not reach other users'
	}
	_, where, hasWhere := strings.Cut(strings.ToLower(q.body), "where")
	if hasWhere && ownerColumn.MatchString(where) {
		return ""
	}
	if privilegedPrefix.MatchString(q.name) || unscopedMarker.MatchString(q.header) {
		return ""
	}
	return fmt.Sprintf("%s:%d: query %s filters by no owner column (owner_id, user_id, recipient_id, tenant_id). "+
		"Scope it, name it Admin*/Operator*/System*/Purge*, or declare it with a `-- unscoped: <reason>` line under `-- name:`",
		q.file, q.line, q.name)
}

// TestUnscopedQueriesAreDeclared makes every query that can reach another
// user's rows a visible, reviewed decision instead of an accident.
func TestUnscopedQueriesAreDeclared(t *testing.T) {
	for _, q := range allQueries(t) {
		if strings.Contains(q.file, "/sql/platform/") {
			continue // platform tables (idempotency keys, River) have no owner
		}
		if msg := unscopedViolation(q); msg != "" {
			t.Error(msg)
		}
	}
}

// TestOperatorQueriesAreCalledOnlyFromOperatorCode keeps Admin*/Operator*
// queries out of user-facing paths: the generated method may be called only
// from an operator feature, the admin module, or a function that itself says
// it is an operator path.
func TestOperatorQueriesAreCalledOnlyFromOperatorCode(t *testing.T) {
	operatorOnly := map[string]bool{}
	for _, q := range allQueries(t) {
		if operatorOnlyPrefix.MatchString(q.name) {
			operatorOnly[q.name] = true
		}
	}
	err := filepath.WalkDir("../internal/modules", func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !strings.HasSuffix(path, ".go") || strings.HasSuffix(path, "_test.go") {
			return err
		}
		for _, msg := range operatorCallViolations(filepath.ToSlash(path), operatorOnly) {
			t.Error(msg)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

func operatorCallViolations(path string, operatorOnly map[string]bool) []string {
	if strings.Contains(path, "/features/operator/") || strings.Contains(path, "/modules/admin/") {
		return nil
	}
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, path, nil, parser.SkipObjectResolution)
	if err != nil {
		return []string{fmt.Sprintf("%s: %v", path, err)}
	}
	var out []string
	for _, decl := range file.Decls {
		fn, ok := decl.(*ast.FuncDecl)
		if !ok || fn.Body == nil || operatorOnlyPrefix.MatchString(fn.Name.Name) {
			continue
		}
		ast.Inspect(fn.Body, func(n ast.Node) bool {
			call, ok := n.(*ast.CallExpr)
			if !ok {
				return true
			}
			if sel, ok := call.Fun.(*ast.SelectorExpr); ok && operatorOnly[sel.Sel.Name] {
				out = append(out, fmt.Sprintf("%s: %s calls operator-only query %s outside operator code "+
					"(move it to features/operator, or name the function Admin*/Operator*)",
					fset.Position(call.Pos()), fn.Name.Name, sel.Sel.Name))
			}
			return true
		})
	}
	return out
}

func allQueries(t *testing.T) []sqlQuery {
	t.Helper()
	var out []sqlQuery
	err := filepath.WalkDir("../sql", func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || filepath.Ext(path) != ".sql" {
			return err
		}
		src, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		out = append(out, parseQueries(filepath.ToSlash(path), string(src))...)
		return nil
	})
	if err != nil {
		t.Fatalf("walk sql: %v", err)
	}
	return out
}

func TestUnscopedViolationSelfTest(t *testing.T) {
	src := "-- name: GetByID :one\nSELECT id FROM m.t WHERE id = $1;\n" +
		"-- name: GetOwned :one\nSELECT id FROM m.t WHERE id = $1 AND owner_id = $2;\n" +
		"-- name: AdminList :many\nSELECT id FROM m.t ORDER BY id;\n" +
		"-- name: ReloadForWorker :one\n-- unscoped: the media worker reloads by id\nSELECT id FROM m.t WHERE id = $1;\n" +
		"-- name: DeleteAny :exec\nDELETE FROM m.t WHERE id = $1;\n" +
		"-- name: Create :one\nINSERT INTO m.t (id) VALUES ($1) RETURNING id;\n" +
		"-- name: Empty :one\n-- unscoped:\nSELECT id FROM m.t WHERE id = $1;\n"
	var bad []string
	for _, q := range parseQueries("x.sql", src) {
		if unscopedViolation(q) != "" {
			bad = append(bad, q.name)
		}
	}
	if strings.Join(bad, ",") != "GetByID,DeleteAny,Empty" {
		t.Fatalf("violations = %v, want GetByID,DeleteAny,Empty", bad)
	}
	dir := t.TempDir()
	goSrc := "package p\nfunc List(q Q) { q.AdminListTasks() }\nfunc AdminList(q Q) { q.AdminListTasks() }\n"
	path := filepath.Join(dir, "x.go")
	if err := os.WriteFile(path, []byte(goSrc), 0o600); err != nil {
		t.Fatal(err)
	}
	if got := operatorCallViolations(filepath.ToSlash(path), map[string]bool{"AdminListTasks": true}); len(got) != 1 {
		t.Fatalf("operator call violations = %v, want exactly the one in List", got)
	}
}
