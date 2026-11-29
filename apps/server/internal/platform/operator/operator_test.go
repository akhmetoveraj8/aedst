package operator_test

import (
	"context"
	"encoding/json"
	"testing"

	platformauth "github.com/aedst/server/internal/platform/auth"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
)

func command(action string) operator.Command {
	return operator.Command{
		Action: action, Unit: "owner",
		Prepare: func(operator.Args) (operator.Invocation, error) { return operator.Invocation{}, nil },
		Apply:   func(context.Context, string, operator.Invocation) (operator.Result, error) { return nil, nil },
	}
}

func TestRegister_RejectsIncompleteAndDuplicateCommands(t *testing.T) {
	r := operator.NewRegistry()
	r.Register(command("thing.do"))
	for name, c := range map[string]operator.Command{
		"duplicate":  command("thing.do"),
		"no unit":    {Action: "a.b", Prepare: command("").Prepare, Apply: command("").Apply},
		"no apply":   {Action: "a.c", Unit: "owner", Prepare: command("").Prepare},
		"no prepare": {Action: "a.d", Unit: "owner", Apply: command("").Apply},
	} {
		func() {
			defer func() {
				if recover() == nil {
					t.Errorf("%s: Register did not panic", name)
				}
			}()
			r.Register(c)
		}()
	}
	if _, ok := r.Lookup("thing.do"); !ok {
		t.Fatal("the first registration must stay")
	}
}

func TestArgs_ReadValuesBackAfterAJSONRoundTrip(t *testing.T) {
	raw, err := json.Marshal(operator.Args{"n": int64(42), "on": true, "s": "x"})
	if err != nil {
		t.Fatal(err)
	}
	var back operator.Args
	if err := json.Unmarshal(raw, &back); err != nil {
		t.Fatal(err)
	}
	if back.Int("n") != 42 || !back.Bool("on") || back.String("s") != "x" {
		t.Fatalf("Int=%d Bool=%v String=%q", back.Int("n"), back.Bool("on"), back.String("s"))
	}
	if back.Int("s") != 0 || back.Bool("n") || back.String("n") != "" {
		t.Fatal("a value of another type must read as the zero value")
	}
}

func TestAsService_PresentsTheServiceToken(t *testing.T) {
	ctx, err := operator.AsService(platformauth.WithBearer(context.Background(), "operator"), func(context.Context) (string, error) { return "svc", nil })
	if err != nil {
		t.Fatal(err)
	}
	if got, _ := platformauth.BearerFromContext(ctx); got != "svc" {
		t.Fatalf("bearer = %q, want the service token", got)
	}
	if _, err := operator.AsService(context.Background(), nil); sharederrors.KindOf(err) != sharederrors.KindFailedPrecondition {
		t.Fatalf("no identity: %v", err)
	}
}
