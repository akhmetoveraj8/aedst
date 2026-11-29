package module

import (
	"context"
	"net/http"
	"net/http/httptest"
	"testing"

	"connectrpc.com/connect/v2"

	tasksv1 "github.com/aedst/server/gen/go/aedst/tasks/v1"
	tasksv1connect "github.com/aedst/server/gen/go/aedst/tasks/v1/tasksv1connect"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	platformauth "github.com/aedst/server/internal/platform/auth"
	"github.com/aedst/server/internal/platform/config"
	"github.com/aedst/server/internal/platform/modulekit"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
)

type operatorOwner struct {
	tasksv1connect.UnimplementedTasksOperatorServiceHandler
	owner                      ids.ID
	authorization, key, taskID string
}

func (o *operatorOwner) OperatorDeleteTask(ctx context.Context, req *tasksv1.OperatorDeleteTaskRequest) (*tasksv1.OperatorDeleteTaskResponse, error) {
	info, _ := connect.CallInfoForServerContext(ctx)
	o.authorization, o.key, o.taskID = info.RequestHeader().Get("Authorization"), req.GetIdempotencyKey(), req.GetTaskId()
	return &tasksv1.OperatorDeleteTaskResponse{OwnerId: o.owner.String()}, nil
}

// remoteDeleteCommand runs tasks' Remote hook against a fake TasksOperatorService
// and returns the "task.delete" command it offered.
func remoteDeleteCommand(t *testing.T, o *operatorOwner, token operator.TokenSource) operator.Command {
	t.Helper()
	mux := http.NewServeMux()
	mt := modulekit.NewMounter(mux, nil, nil, requestBytes, true)
	modulekit.Mount(mt, tasksv1connect.RegisterTasksOperatorServiceHandler, tasksv1connect.TasksOperatorServiceHandler(o), requestBytes)
	srv := httptest.NewServer(mux)
	t.Cleanup(srv.Close)
	env := modulekit.NewEnv(config.Config{}, nil, nil).For("tasks")
	env.ServiceToken = token
	if err := remote(env, modulekit.RemoteTarget{Name: "tasks", BaseURL: srv.URL, HTTPClient: srv.Client()}); err != nil {
		t.Fatal(err)
	}
	c, ok := env.OperatorCommands().Lookup(tasksapi.OperatorDeleteTask)
	if !ok || c.Unit != "tasks" {
		t.Fatalf("the Remote hook must offer %s as unit tasks, got %+v (%v)", tasksapi.OperatorDeleteTask, c, ok)
	}
	return c
}

func TestRemoteDeleteTask_UsesTheServiceIdentityAndTheEntryKey(t *testing.T) {
	o, task := &operatorOwner{owner: ids.New()}, ids.New()
	c := remoteDeleteCommand(t, o, func(context.Context) (string, error) { return "service-token", nil })
	if c.InTx != nil {
		t.Fatal("a transaction cannot cross processes: the remote command has no InTx")
	}
	if err := c.Available(); err != nil {
		t.Fatal(err)
	}
	inv, err := c.Prepare(operator.Args{"task_id": task.String()})
	if err != nil {
		t.Fatal(err)
	}
	// An operator token on the context must NOT be what the job presents.
	res, err := c.Apply(platformauth.WithBearer(context.Background(), "operator-token"), "audit-1", inv)
	if err != nil || res["owner_id"] != o.owner.String() {
		t.Fatalf("Apply = %v, %v", res, err)
	}
	if o.authorization != "Bearer service-token" || o.key != "audit-1" || o.taskID != task.String() {
		t.Errorf("owner saw %+v", o)
	}
}

func TestRemoteDeleteTask_WithoutAServiceIdentityIsRefused(t *testing.T) {
	c := remoteDeleteCommand(t, &operatorOwner{owner: ids.New()}, nil)
	if sharederrors.KindOf(c.Available()) != sharederrors.KindFailedPrecondition {
		t.Errorf("Available = %v, want FailedPrecondition", c.Available())
	}
	inv, _ := c.Prepare(operator.Args{"task_id": ids.New().String()})
	if _, err := c.Apply(context.Background(), "k", inv); sharederrors.KindOf(err) != sharederrors.KindFailedPrecondition {
		t.Errorf("Apply = %v, want FailedPrecondition and no call", err)
	}
}

func TestDeleteTaskCommand_PrepareRejectsABadTarget(t *testing.T) {
	c := deleteTaskCommand(nil, func(context.Context, string, ids.ID) (ids.ID, error) { return ids.Nil, nil }, nil)
	if _, err := c.Prepare(operator.Args{"task_id": "nope"}); sharederrors.KindOf(err) != sharederrors.KindValidation {
		t.Fatalf("Prepare = %v, want Validation", err)
	}
	if _, err := c.Apply(context.Background(), "k", operator.Invocation{Target: operator.Target{Kind: "user", ID: ids.New().String()}}); sharederrors.KindOf(err) != sharederrors.KindValidation {
		t.Fatalf("Apply on a non-task target = %v, want Validation", err)
	}
}
