package architecturetest

import (
	"go/ast"
	"go/parser"
	"go/token"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
)

// A unit that is not hosted by a process is still a consumer of the events that
// process publishes. modulekit.Module.Consumes is the static catalog of what each
// unit subscribes to (Plan.RegisterConsumers feeds it to every other process).
// If the catalog and the real subscriptions drift, a producer silently drops an
// event for the unit in the next topology. They cannot drift when both come from
// ONE events.Bindings table in the unit's infrastructure/events: Consumes() and
// Subscribe read the same table. This file enforces that shape; at startup
// modulekit.Plan.VerifySubscriptions checks the running registry as well.

// bindingsDecl is what one infrastructure/events package declares.
type bindingsDecl struct {
	consumers []string // consumer names of every events.Bindings element
	direct    []string // positions of registry.Subscribe(type, consumer, handler) calls
}

// scanEventsPackage finds events.Bindings literals and direct 3-argument
// Subscribe calls in files.
func scanEventsPackage(fset *token.FileSet, files []*ast.File) bindingsDecl {
	var out bindingsDecl
	for _, f := range files {
		_, consts := fileScope(f)
		ast.Inspect(f, func(n ast.Node) bool {
			switch x := n.(type) {
			case *ast.CompositeLit:
				if !isBindingsType(x.Type) {
					return true
				}
				for _, el := range x.Elts {
					if c := bindingConsumer(el, consts); c != "" {
						out.consumers = append(out.consumers, c)
					}
				}
				return false
			case *ast.CallExpr:
				if sel, ok := x.Fun.(*ast.SelectorExpr); ok && sel.Sel.Name == "Subscribe" && len(x.Args) == 3 {
					out.direct = append(out.direct, fset.Position(x.Pos()).String())
				}
			}
			return true
		})
	}
	return out
}

// isBindingsType matches events.Bindings[D] (an index expression over a selector).
func isBindingsType(e ast.Expr) bool {
	idx, ok := e.(*ast.IndexExpr)
	return ok && isSelector(idx.X, "Bindings")
}

// bindingConsumer returns the Consumer of one Bindings element, written with the
// promoted field ({EventType: ..., Consumer: ..., Handle: ...}) or through the
// embedded struct ({Subscription: events.Subscription{...}, Handle: ...}).
func bindingConsumer(el ast.Expr, consts map[string]string) string {
	item, ok := el.(*ast.CompositeLit)
	if !ok {
		return ""
	}
	for _, field := range item.Elts {
		kv, ok := field.(*ast.KeyValueExpr)
		if !ok {
			continue
		}
		key, _ := kv.Key.(*ast.Ident)
		if key != nil && key.Name == "Consumer" {
			return resolveString(kv.Value, consts)
		}
		if key == nil || key.Name != "Subscription" {
			continue
		}
		sub, ok := kv.Value.(*ast.CompositeLit)
		if !ok {
			continue
		}
		for _, f := range sub.Elts {
			if kv, ok := f.(*ast.KeyValueExpr); ok {
				if key, _ := kv.Key.(*ast.Ident); key != nil && key.Name == "Consumer" {
					return resolveString(kv.Value, consts)
				}
			}
		}
	}
	return ""
}

// handWrittenConsumes returns the positions of []modulekit.Consume literals and
// reports how the module sets Module.Consumes: "" (not at all), "derived" (any
// expression that is not a literal) or "literal".
func handWrittenConsumes(fset *token.FileSet, files []*ast.File) (literals []string, field string) {
	for _, f := range files {
		ast.Inspect(f, func(n ast.Node) bool {
			if lit, ok := n.(*ast.CompositeLit); ok {
				if arr, ok := lit.Type.(*ast.ArrayType); ok && isSelector(arr.Elt, "Consume") {
					literals = append(literals, fset.Position(lit.Pos()).String())
				}
			}
			kv, ok := n.(*ast.KeyValueExpr)
			if !ok {
				return true
			}
			if key, _ := kv.Key.(*ast.Ident); key != nil && key.Name == "Consumes" {
				field = "derived"
				if _, isLit := kv.Value.(*ast.CompositeLit); isLit {
					field = "literal"
				}
			}
			return true
		})
	}
	return literals, field
}

func TestConsumersAreDeclaredOnceInABindingsTable(t *testing.T) {
	total := 0
	defer func() {
		// Not vacuous: the shipped consumers must be seen.
		if total < 15 {
			t.Errorf("found %d declared consumers, want at least 15 (notifications 3 + search 5 + webhooks 7): the parser stopped matching", total)
		}
	}()
	for _, name := range moduleNames(t) {
		fset, mod := parseDir(t, filepath.Join(modulesDir, name, "module"))
		literals, field := handWrittenConsumes(fset, mod)
		for _, pos := range literals {
			t.Errorf("module %q: %s: a hand-written []modulekit.Consume: pass the Subscriptions of the events.Bindings table its infrastructure/events subscribes with", name, pos)
		}

		dirs, _ := filepath.Glob(filepath.Join(modulesDir, name, featuresDir, "*", "infrastructure", "events"))
		var decl bindingsDecl
		for _, dir := range append([]string{filepath.Join(modulesDir, name, "infrastructure", "events")}, dirs...) {
			fs, files := parseDir(t, dir)
			d := scanEventsPackage(fs, files)
			decl.consumers = append(decl.consumers, d.consumers...)
			decl.direct = append(decl.direct, d.direct...)
		}
		total += len(decl.consumers)
		for _, pos := range decl.direct {
			t.Errorf("module %q: %s: subscribes directly; declare the consumer in its events.Bindings table instead", name, pos)
		}
		switch {
		case len(decl.consumers) > 0 && field != "derived":
			t.Errorf("module %q declares %d consumers but its Register call does not set Consumes from them (Consumes: events.Consumes())", name, len(decl.consumers))
		case len(decl.consumers) == 0 && field != "":
			t.Errorf("module %q sets Consumes but declares no events.Bindings", name)
		}
		queueKey := strings.ReplaceAll(name, "/", "_") + "."
		for _, c := range decl.consumers {
			if !strings.HasPrefix(c, queueKey) {
				t.Errorf("module %q: consumer %q must start with %q: the prefix selects the unit's event queue (events.QueueFor)", name, c, queueKey)
			}
		}
	}
}

// The checker itself: a hand-written catalog and a direct subscription are caught.
func TestConsumesCheckerSelfTest(t *testing.T) {
	parse := func(body string) (*token.FileSet, []*ast.File) {
		fset := token.NewFileSet()
		f, err := parser.ParseFile(fset, "x.go", "package p\nconst completed = \"n.completed\"\n"+body, 0)
		if err != nil {
			t.Fatal(err)
		}
		return fset, []*ast.File{f}
	}
	fset, files := parse(`
	var bindings = events.Bindings[deps]{
		{Subscription: events.Subscription{EventType: tasksapi.DoneType, Consumer: completed}, Handle: h},
		{EventType: mediaapi.ReadyType, Consumer: "n.ready", Handle: h},
	}
	func Subscribe(r R, d deps) { bindings.Subscribe(r, d) }`)
	if d := scanEventsPackage(fset, files); len(d.consumers) != 2 || d.consumers[0] != "n.completed" || len(d.direct) != 0 {
		t.Fatalf("a Bindings table was misread: %+v", d)
	}
	fset, files = parse(`func Subscribe(r R) { r.Subscribe(tasksapi.DoneType, "n.completed", h) }`)
	if d := scanEventsPackage(fset, files); len(d.direct) != 1 {
		t.Fatalf("a direct subscription was not reported: %+v", d)
	}
	fset, files = parse(`func init() { modulekit.Register(modulekit.Module{Consumes: []modulekit.Consume{{EventType: "a", Consumer: "n.a"}}}) }`)
	if lits, field := handWrittenConsumes(fset, files); len(lits) != 1 || field != "literal" {
		t.Fatalf("a hand-written catalog was not reported: %v %q", lits, field)
	}
	fset, files = parse(`func init() { modulekit.Register(modulekit.Module{Consumes: events.Consumes()}) }`)
	if lits, field := handWrittenConsumes(fset, files); len(lits) != 0 || field != "derived" {
		t.Fatalf("a derived catalog was reported: %v %q", lits, field)
	}
}

// fileScope returns the file's import aliases (name -> path) and string constants.
func fileScope(f *ast.File) (imports map[string]string, consts map[string]string) {
	imports, consts = map[string]string{}, map[string]string{}
	for _, imp := range f.Imports {
		path, _ := strconv.Unquote(imp.Path.Value)
		alias := path[strings.LastIndex(path, "/")+1:]
		if imp.Name != nil {
			alias = imp.Name.Name
		}
		imports[alias] = path
	}
	for _, d := range f.Decls {
		gen, ok := d.(*ast.GenDecl)
		if !ok || gen.Tok != token.CONST {
			continue
		}
		for _, spec := range gen.Specs {
			vs := spec.(*ast.ValueSpec)
			for i, id := range vs.Names {
				if i < len(vs.Values) {
					if lit, ok := vs.Values[i].(*ast.BasicLit); ok && lit.Kind == token.STRING {
						consts[id.Name], _ = strconv.Unquote(lit.Value)
					}
				}
			}
		}
	}
	return imports, consts
}

// resolveString returns the value of a string literal or a constant of the file.
func resolveString(e ast.Expr, consts map[string]string) string {
	switch v := e.(type) {
	case *ast.BasicLit:
		if v.Kind == token.STRING {
			s, _ := strconv.Unquote(v.Value)
			return s
		}
	case *ast.Ident:
		return consts[v.Name]
	}
	return ""
}

func isSelector(e ast.Expr, name string) bool {
	sel, ok := e.(*ast.SelectorExpr)
	return ok && sel.Sel.Name == name
}
