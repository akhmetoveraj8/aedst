package architecturetest

import (
	"go/ast"
	"go/parser"
	"go/token"
	"io/fs"
	"path/filepath"
	"strings"
	"testing"
)

// Modules publish integration events only through the typed events.Publish: the
// payload type declares its event type and version (events.Payload), so a
// producer cannot send a payload under the wrong name or version. A raw
// Publisher.Publish(ctx, tx, type, version, key, payload) call in a module is
// the untyped path and fails here.

// rawPublishCalls returns the positions of six-argument .Publish calls in files.
func rawPublishCalls(fset *token.FileSet, files []*ast.File) []string {
	var out []string
	for _, f := range files {
		ast.Inspect(f, func(n ast.Node) bool {
			call, ok := n.(*ast.CallExpr)
			if !ok {
				return true
			}
			if sel, ok := call.Fun.(*ast.SelectorExpr); ok && sel.Sel.Name == "Publish" && len(call.Args) == 6 {
				out = append(out, fset.Position(call.Pos()).String())
			}
			return true
		})
	}
	return out
}

func TestModulesPublishOnlyTypedPayloads(t *testing.T) {
	fset := token.NewFileSet()
	var files []*ast.File
	err := filepath.WalkDir(modulesDir, func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !strings.HasSuffix(path, ".go") || strings.HasSuffix(path, "_test.go") {
			return err
		}
		f, err := parser.ParseFile(fset, path, nil, 0)
		if err != nil {
			return err
		}
		files = append(files, f)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	if len(files) < 100 {
		t.Fatalf("parsed only %d module files: the walk is broken", len(files))
	}
	for _, pos := range rawPublishCalls(fset, files) {
		t.Errorf("%s: raw Publisher.Publish; use events.Publish(ctx, publisher, tx, key, payload) with a payload type that declares EventType/EventVersion", pos)
	}
}

func TestRawPublishCheckerSelfTest(t *testing.T) {
	fset := token.NewFileSet()
	f, err := parser.ParseFile(fset, "x.go", `package p
func a() { p.Publish(ctx, tx, "t.v1.X", 1, key, payload) }
func b() { events.Publish(ctx, p, tx, key, payload) }`, 0)
	if err != nil {
		t.Fatal(err)
	}
	if got := rawPublishCalls(fset, []*ast.File{f}); len(got) != 1 {
		t.Fatalf("found %v, want exactly the raw call", got)
	}
}
