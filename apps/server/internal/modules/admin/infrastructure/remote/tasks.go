// Package remote holds admin's network clients for the READS it composes (task
// list, task stats, device count) when the owning module is not hosted in this
// process (AEDST_MODULE_<NAME>_URL). They forward the operator's own bearer token
// (modulekit.NewClient), so the owner applies its own role policy to the same
// person. Mutations are not here: each owner offers them as operator commands
// over its own client (internal/platform/operator, <owner>/module/operator.go).
package remote

import (
	"context"

	tasksv1 "github.com/aedst/server/gen/go/aedst/tasks/v1"
	tasksv1connect "github.com/aedst/server/gen/go/aedst/tasks/v1/tasksv1connect"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	"github.com/aedst/server/internal/platform/modulekit"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
	"github.com/aedst/server/internal/shared/pagination"
)

// Tasks is the read side of the tasks module reached over TasksOperatorService.
type Tasks struct {
	client tasksv1connect.TasksOperatorServiceClient
}

// NewTasks builds the client of the tasks module at target.
func NewTasks(target modulekit.RemoteTarget) *Tasks {
	return &Tasks{client: tasksv1connect.NewTasksOperatorServiceClient(modulekit.NewClient(target))}
}

func (t *Tasks) ListAllTasks(ctx context.Context, ownerID *ids.ID, search string, limit int32, after *pagination.Cursor) (tasksapi.ListResult, error) {
	req := &tasksv1.ListAllTasksRequest{Query: search, PageSize: limit}
	if ownerID != nil {
		req.OwnerId = ownerID.String()
	}
	if after != nil {
		req.PageToken = after.Encode()
	}
	res, err := t.client.ListAllTasks(ctx, req)
	if err != nil {
		return tasksapi.ListResult{}, modulekit.ErrorFromConnect("admin.remote.ListAllTasks", err)
	}
	out := tasksapi.ListResult{Tasks: make([]tasksapi.Task, 0, len(res.GetTasks()))}
	for _, pt := range res.GetTasks() {
		task, err := taskFromProto(pt)
		if err != nil {
			return tasksapi.ListResult{}, err
		}
		out.Tasks = append(out.Tasks, task)
	}
	if tok := res.GetNextPageToken(); tok != "" {
		if out.Next, err = pagination.Decode(tok, tasksapi.AdminSortToken); err != nil {
			return tasksapi.ListResult{}, sharederrors.Wrap("admin.remote.ListAllTasks", err)
		}
	}
	return out, nil
}

func (t *Tasks) Stats(ctx context.Context) (tasksapi.AdminStats, error) {
	res, err := t.client.GetAllTaskStats(ctx, &tasksv1.GetAllTaskStatsRequest{})
	if err != nil {
		return tasksapi.AdminStats{}, modulekit.ErrorFromConnect("admin.remote.Stats", err)
	}
	return tasksapi.AdminStats{Total: res.GetTotal(), Done: res.GetDone(), Overdue: res.GetOverdue()}, nil
}

func taskFromProto(p *tasksv1.Task) (tasksapi.Task, error) {
	id, err := ids.Parse(p.GetId())
	if err != nil {
		return tasksapi.Task{}, sharederrors.Wrap("admin.remote.task", err)
	}
	owner, err := ids.Parse(p.GetCreatedBy())
	if err != nil {
		return tasksapi.Task{}, sharederrors.Wrap("admin.remote.task", err)
	}
	t := tasksapi.Task{
		ID: id, UserID: owner, Title: p.GetTitle(), Description: p.GetDescription(),
		Status: statusFromProto(p.GetStatus()), Priority: priorityFromProto(p.GetPriority()),
		CreatedAt: p.GetCreatedAt().AsTime(), UpdatedAt: p.GetUpdatedAt().AsTime(), Version: int(p.GetVersion()),
	}
	if p.GetDueDate() != nil {
		d := p.GetDueDate().AsTime()
		t.DueDate = &d
	}
	if p.GetCompletedAt() != nil {
		c := p.GetCompletedAt().AsTime()
		t.CompletedAt = &c
	}
	return t, nil
}

func statusFromProto(s tasksv1.TaskStatus) tasksapi.Status {
	switch s {
	case tasksv1.TaskStatus_TASK_STATUS_TODO:
		return tasksapi.StatusTodo
	case tasksv1.TaskStatus_TASK_STATUS_IN_PROGRESS:
		return tasksapi.StatusInProgress
	case tasksv1.TaskStatus_TASK_STATUS_DONE:
		return tasksapi.StatusDone
	default:
		return ""
	}
}

func priorityFromProto(p tasksv1.TaskPriority) tasksapi.Priority {
	switch p {
	case tasksv1.TaskPriority_TASK_PRIORITY_LOW:
		return tasksapi.PriorityLow
	case tasksv1.TaskPriority_TASK_PRIORITY_MEDIUM:
		return tasksapi.PriorityMedium
	case tasksv1.TaskPriority_TASK_PRIORITY_HIGH:
		return tasksapi.PriorityHigh
	case tasksv1.TaskPriority_TASK_PRIORITY_URGENT:
		return tasksapi.PriorityUrgent
	default:
		return ""
	}
}
