package module

import (
	"context"

	"github.com/jackc/pgx/v5"

	tasksv1 "github.com/aedst/server/gen/go/aedst/tasks/v1"
	tasksv1connect "github.com/aedst/server/gen/go/aedst/tasks/v1/tasksv1connect"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	"github.com/aedst/server/internal/platform/modulekit"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
)

// The operator mutations tasks offers to the auditor (internal/platform/operator).
// Admin audits them; tasks performs them. Adding one is a command here, not an
// edit of the admin module.

// targetTask is the audit target kind of a task.
const targetTask = "task"

// deleteTaskCommand is "task.delete". inTx runs in the audit entry's transaction
// (tasks shares admin's database); apply is idempotent on the audit entry id and
// runs in-process (tasks on its own database) or over the network (remote tasks).
// Both delete any owner's task and return the owner.
func deleteTaskCommand(
	inTx func(ctx context.Context, tx pgx.Tx, id ids.ID) (ids.ID, error),
	apply func(ctx context.Context, key string, id ids.ID) (ids.ID, error),
	available func() error,
) operator.Command {
	result := func(owner ids.ID, err error) (operator.Result, error) {
		if err != nil {
			return nil, err
		}
		return operator.Result{"owner_id": owner.String()}, nil
	}
	c := operator.Command{
		Action:         tasksapi.OperatorDeleteTask,
		ReasonRequired: true,
		Prepare: func(args operator.Args) (operator.Invocation, error) {
			id, err := ids.Parse(args.String("task_id"))
			if err != nil {
				return operator.Invocation{}, sharederrors.Validation("tasks.operator", "task_id must be a UUID")
			}
			return operator.Invocation{Target: operator.Target{Kind: targetTask, ID: id.String()}, Args: operator.Args{}}, nil
		},
		Apply: func(ctx context.Context, key string, inv operator.Invocation) (operator.Result, error) {
			id, err := targetID(inv)
			if err != nil {
				return nil, err
			}
			return result(apply(ctx, key, id))
		},
		Available: available,
	}
	if inTx != nil {
		c.InTx = func(ctx context.Context, tx pgx.Tx, inv operator.Invocation) (operator.Result, error) {
			id, err := targetID(inv)
			if err != nil {
				return nil, err
			}
			return result(inTx(ctx, tx, id))
		}
	}
	return c
}

// targetID reads the task id of an invocation, also of a pending audit entry
// written before a restart.
func targetID(inv operator.Invocation) (ids.ID, error) {
	id, err := ids.Parse(inv.Target.ID)
	if err != nil || inv.Target.Kind != targetTask {
		return ids.Nil, sharederrors.Validation("tasks.operator", "the invocation has no valid task target")
	}
	return id, nil
}

// remoteOperator applies tasks' operator commands over TasksOperatorService, for a
// process that does not host tasks. It runs in the audit-first job, which has no
// operator token: it presents the process's service identity ("internal" role).
type remoteOperator struct {
	client tasksv1connect.TasksOperatorServiceClient
	token  operator.TokenSource
}

func (r remoteOperator) available() error {
	if r.token == nil {
		return operator.ErrNoServiceIdentity()
	}
	return nil
}

func (r remoteOperator) deleteTask(ctx context.Context, key string, id ids.ID) (ids.ID, error) {
	ctx, err := operator.AsService(ctx, r.token)
	if err != nil {
		return ids.Nil, err
	}
	res, err := r.client.OperatorDeleteTask(ctx, &tasksv1.OperatorDeleteTaskRequest{TaskId: id.String(), IdempotencyKey: key})
	if err != nil {
		return ids.Nil, modulekit.ErrorFromConnect("tasks.remote.OperatorDeleteTask", err)
	}
	owner, err := ids.Parse(res.GetOwnerId())
	if err != nil {
		return ids.Nil, sharederrors.Wrap("tasks.remote.OperatorDeleteTask", err)
	}
	return owner, nil
}
