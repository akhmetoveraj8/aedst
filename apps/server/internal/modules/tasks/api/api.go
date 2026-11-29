// Package api is the tasks module's public boundary: the only package of
// modules/tasks that cmd/server and other modules may import (enforced by
// architecturetest). It exposes the owner-scoped Service (transport), the
// operator AdminService (admin module), and the integration events in
// events.go (notifications and search consume them).
//
// It is shared by the module's features (features/<feature>): they implement
// these interfaces and import this package, never the reverse. tasks/module
// composes the features into Service and asserts the result satisfies it.
package api

import (
	"context"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/aedst/server/internal/modules/tasks/domain"
	"github.com/aedst/server/internal/shared/ids"
	"github.com/aedst/server/internal/shared/pagination"
)

type (
	Task       = domain.Task
	Patch      = domain.Patch
	Status     = domain.Status
	Priority   = domain.Priority
	ListParams = domain.ListParams
	Stats      = domain.Stats
	ListResult = domain.ListResult
)

const (
	StatusTodo       = domain.StatusTodo
	StatusInProgress = domain.StatusInProgress
	StatusDone       = domain.StatusDone

	PriorityLow    = domain.PriorityLow
	PriorityMedium = domain.PriorityMedium
	PriorityHigh   = domain.PriorityHigh
	PriorityUrgent = domain.PriorityUrgent
)

// Service is everything a transport handler can do with tasks. It is
// satisfied by the composition of features/core and features/completion
// (tasks/module). Every method takes userID explicitly,
// derived by the caller from the authenticated context — see
// api/proto/aedst/tasks/v1/tasks.proto's service doc comment.
type Service interface {
	// CreateTask persists a new task. idempotencyKey, if non-empty, lets a
	// client-retried request return the originally created task instead of
	// creating a duplicate — see internal/platform/idempotency.
	CreateTask(ctx context.Context, userID ids.ID, title, description string, priority Priority, dueDate *time.Time, idempotencyKey string) (Task, error)
	GetTask(ctx context.Context, userID, id ids.ID) (Task, error)
	ListTasks(ctx context.Context, params ListParams) (ListResult, error)
	// UpdateTask applies patch atomically. A non-nil expectedVersion makes it
	// conditional on the task still being at that version (Conflict otherwise).
	UpdateTask(ctx context.Context, userID, id ids.ID, patch Patch, expectedVersion *int, idempotencyKey string) (Task, error)
	DeleteTask(ctx context.Context, userID, id ids.ID, idempotencyKey string) error
	// CompleteTask and ReopenTask are idempotent.
	CompleteTask(ctx context.Context, userID, id ids.ID) (Task, error)
	ReopenTask(ctx context.Context, userID, id ids.ID) (Task, error)
	GetStats(ctx context.Context, userID ids.ID) (Stats, error)
}

// AdminStats are counts over every owner's tasks.
type AdminStats = domain.AdminStats

// AdminSortToken is the cursor ordering of AdminService.ListAllTasks.
const AdminSortToken = domain.AdminSortToken

// OperatorDeleteTask is the operator command (internal/platform/operator) that
// deletes any owner's task. Args: "task_id". Audited as this action name: never
// rename it.
const OperatorDeleteTask = "task.delete"

// AdminService is the operator view of tasks, used only by the admin module
// (behind the admin role policy). It is not owner-scoped. DeleteTaskTx is called
// only by tasks' own operator command (module/operator.go), inside the audit
// entry's transaction: no other module calls a *Tx method of this api.
type AdminService interface {
	ListAllTasks(ctx context.Context, ownerID *ids.ID, search string, limit int32, after *pagination.Cursor) (ListResult, error)
	DeleteTaskTx(ctx context.Context, tx pgx.Tx, id ids.ID) (owner ids.ID, err error)
	Stats(ctx context.Context) (AdminStats, error)
	CountByOwners(ctx context.Context, owners []ids.ID) (map[ids.ID]int64, error)
}

// OperatorService is the network-safe part of the operator surface: plain values,
// no transaction, safe to repeat. The admin module uses it (through the
// TasksOperatorService RPCs) when tasks is not hosted in its process; it is the
// replacement for AdminService.DeleteTaskTx across a process boundary.
type OperatorService interface {
	// DeleteTask deletes any owner's task and returns the owner. A repeated call
	// with the same key and task returns the first result.
	DeleteTask(ctx context.Context, idempotencyKey string, id ids.ID) (owner ids.ID, err error)
}
