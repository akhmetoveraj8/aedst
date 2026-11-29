package operator_test

import (
	"context"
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
	if got := r.Actions(); len(got) != 1 || got[0] != "thing.do" {
		t.Fatalf("Actions = %v", got)
	}
}

func TestRun_NeedsAnAuditor(t *testing.T) {
	r := operator.NewRegistry()
	r.Register(command("thing.do"))
	if _, err := r.Run(context.Background(), operator.Actor{}, "thing.do", nil, ""); sharederrors.KindOf(err) != sharederrors.KindFailedPrecondition {
		t.Fatalf("an unaudited operator mutation must not run: %v", err)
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
