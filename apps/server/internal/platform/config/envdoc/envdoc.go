// Package envdoc reads the environment variables the modules own. A module's
// configuration is the struct type Config in internal/modules/<name>/module
// (declared to modulekit as Module.Config and parsed with caarlos0/env); the
// platform never imports a module, so the configuration reference
// (scripts/gen-config-docs) and the "every variable is documented" tests read the
// declarations from source instead.
package envdoc

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"strconv"
	"strings"
)

// Var is one environment variable of a module's Config.
type Var struct {
	Env      string
	Type     string // bool, int, string, list, map
	Default  string
	Doc      string
	Required bool
}

// Module is the variables of one module, in declaration order.
type Module struct {
	Name string
	Vars []Var
}

// Modules reads modulesDir/<name>/module/*.go for a struct type named Config and
// returns the modules that declare one, sorted by name.
func Modules(modulesDir string) ([]Module, error) {
	entries, err := os.ReadDir(modulesDir)
	if err != nil {
		return nil, fmt.Errorf("envdoc: %w", err)
	}
	var out []Module
	for _, e := range entries {
		if !e.IsDir() {
			continue
		}
		vars, err := moduleVars(filepath.Join(modulesDir, e.Name(), "module"))
		if err != nil {
			return nil, err
		}
		if len(vars) > 0 {
			out = append(out, Module{Name: e.Name(), Vars: vars})
		}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name < out[j].Name })
	return out, nil
}

func moduleVars(dir string) ([]Var, error) {
	files, err := filepath.Glob(filepath.Join(dir, "*.go"))
	if err != nil {
		return nil, fmt.Errorf("envdoc: glob %s: %w", dir, err)
	}
	fset := token.NewFileSet()
	var out []Var
	for _, file := range files {
		if strings.HasSuffix(file, "_test.go") {
			continue
		}
		f, err := parser.ParseFile(fset, file, nil, parser.ParseComments)
		if err != nil {
			return nil, fmt.Errorf("envdoc: parse %s: %w", file, err)
		}
		ast.Inspect(f, func(n ast.Node) bool {
			ts, ok := n.(*ast.TypeSpec)
			if !ok || ts.Name.Name != "Config" {
				return true
			}
			if st, ok := ts.Type.(*ast.StructType); ok {
				out = append(out, structVars(st)...)
			}
			return false
		})
	}
	return out, nil
}

func structVars(st *ast.StructType) []Var {
	var out []Var
	for _, fld := range st.Fields.List {
		if fld.Tag == nil {
			continue
		}
		raw, _ := strconv.Unquote(fld.Tag.Value)
		tag := reflect.StructTag(raw)
		env, opts, _ := strings.Cut(tag.Get("env"), ",")
		if env == "" || env == "-" {
			continue
		}
		doc := ""
		switch {
		case fld.Doc != nil:
			doc = fld.Doc.Text()
		case fld.Comment != nil:
			doc = fld.Comment.Text()
		}
		out = append(out, Var{Env: env, Type: typeName(fld.Type), Default: tag.Get("envDefault"), Doc: doc, Required: strings.Contains(opts, "required")})
	}
	return out
}

func typeName(e ast.Expr) string {
	switch t := e.(type) {
	case *ast.ArrayType:
		return "list"
	case *ast.MapType:
		return "map"
	case *ast.Ident:
		switch {
		case t.Name == "bool":
			return "bool"
		case strings.HasPrefix(t.Name, "int"):
			return "int"
		}
	}
	return "string"
}

// Names returns every variable name of mods.
func Names(mods []Module) []string {
	var out []string
	for _, m := range mods {
		for _, v := range m.Vars {
			out = append(out, v.Env)
		}
	}
	return out
}
