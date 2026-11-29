// Package application composes the other modules' api/ packages into the
// operator use cases. Reads (overview, task list) go through the owners' read
// interfaces. Every mutation is an operator command an owning module offered
// (internal/platform/operator): this package audits it, in the same transaction
// as the effect when the owner shares admin's database (commands.go), audit-first
// otherwise (audit_first.go, apply.go). Admin names no owner's mutation method.
package application

import (
	"context"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/aedst/server/internal/modules/admin/domain"
	mediaapi "github.com/aedst/server/internal/modules/media/api"
	notificationsapi "github.com/aedst/server/internal/modules/notifications/api"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
	"github.com/aedst/server/internal/shared/pagination"
	sharedtime "github.com/aedst/server/internal/shared/time"
)

// AuditStore persists the audit log.
type AuditStore interface {
	InsertTx(ctx context.Context, tx pgx.Tx, e domain.AuditEntry) error
	// InsertPendingTx writes an entry in state pending (the audit-first path).
	InsertPendingTx(ctx context.Context, tx pgx.Tx, e domain.AuditEntry) error
	// Get reads one entry with its state; NotFound when it does not exist.
	Get(ctx context.Context, id ids.ID) (domain.AuditEntry, error)
	// Resolve moves a pending entry to applied or failed, once, and records the
	// outcome. It reports false when the entry was no longer pending.
	Resolve(ctx context.Context, id ids.ID, state domain.State, failure string, result map[string]any, at time.Time) (bool, error)
	List(ctx context.Context, limit int, after *pagination.Cursor) ([]domain.AuditEntry, *pagination.Cursor, error)
}

// Tx runs fn in one database transaction.
type Tx interface {
	Run(ctx context.Context, fn func(ctx context.Context, tx pgx.Tx) error) error
}

// PlatformStats reports the async pipeline's health.
type PlatformStats interface {
	JobLag(ctx context.Context) (time.Duration, error)
	PendingJobs(ctx context.Context) (int64, error)
}

// TaskReader is the part of tasks' operator view admin reads (tasksapi.AdminService
// in process, a network client otherwise).
type TaskReader interface {
	ListAllTasks(ctx context.Context, ownerID *ids.ID, search string, limit int32, after *pagination.Cursor) (tasksapi.ListResult, error)
	Stats(ctx context.Context) (tasksapi.AdminStats, error)
}

// DeviceCounter counts active push devices (notifications).
type DeviceCounter interface {
	CountActiveDevices(ctx context.Context) (int64, error)
}

// AuditSortToken binds audit-log page tokens.
const AuditSortToken = "admin:audit:created_at:desc" //nolint:gosec // G101 false positive: a pagination sort-token name, not a credential

// Deps are the composed modules. Media may be nil (storage not configured).
type Deps struct {
	Tasks   TaskReader
	Devices DeviceCounter
	Media   mediaapi.Stats
	// Commands are the operator commands the owning modules offered.
	Commands *operator.Registry
	// SameDatabase reports whether unit's data lives in admin's database, so one
	// transaction can hold the audit entry and the effect. Nil means never.
	SameDatabase func(unit string) bool
	// Queue enqueues admin.apply for the audit-first path.
	Queue    ApplyQueue
	Platform PlatformStats
	Audit    AuditStore
	Tx       Tx
	Clock    sharedtime.Clock
}

type Service struct{ d Deps }

func NewService(d Deps) *Service { return &Service{d: d} }

var _ operator.Auditor = (*Service)(nil)

// Overview aggregates counts from every module.
type Overview struct {
	TasksTotal    int64
	TasksDone     int64
	TasksOverdue  int64
	MediaTotal    int64
	MediaBytes    int64
	PushDevices   int64
	JobLagSeconds int64
	JobsPending   int64
}

func (s *Service) GetOverview(ctx context.Context) (Overview, error) {
	var o Overview
	ts, err := s.d.Tasks.Stats(ctx)
	if err != nil {
		return Overview{}, err
	}
	o.TasksTotal, o.TasksDone, o.TasksOverdue = ts.Total, ts.Done, ts.Overdue
	if s.d.Media != nil {
		if o.MediaTotal, o.MediaBytes, err = s.d.Media.Totals(ctx); err != nil {
			return Overview{}, err
		}
	}
	if o.PushDevices, err = s.d.Devices.CountActiveDevices(ctx); err != nil {
		return Overview{}, err
	}
	lag, err := s.d.Platform.JobLag(ctx)
	if err != nil {
		return Overview{}, err
	}
	o.JobLagSeconds = int64(lag.Seconds())
	if o.JobsPending, err = s.d.Platform.PendingJobs(ctx); err != nil {
		return Overview{}, err
	}
	return o, nil
}

func (s *Service) ListTasks(ctx context.Context, ownerID *ids.ID, query string, pageSize int32, token string) (tasksapi.ListResult, error) {
	after, err := pagination.Decode(token, tasksapi.AdminSortToken)
	if err != nil {
		return tasksapi.ListResult{}, sharederrors.Validation("admin.ListTasks", "invalid page token")
	}
	return s.d.Tasks.ListAllTasks(ctx, ownerID, query, pageSize, after)
}

// DeleteTask deletes any user's task and records why: tasks' operator command.
func (s *Service) DeleteTask(ctx context.Context, actor domain.Actor, taskID ids.ID, reason string) error {
	_, err := s.execute(ctx, actor, tasksapi.OperatorDeleteTask, operator.Args{"task_id": taskID.String()}, reason)
	return err
}

// BroadcastNotification sends a SYSTEM notification through notifications'
// operator command and audits it. userID nil = everyone. The recipient count is
// 0 on the audit-first path (known once applied; it lands in the entry).
func (s *Service) BroadcastNotification(ctx context.Context, actor domain.Actor, userID *ids.ID, title, body, link string) (int64, error) {
	args := operator.Args{"title": title, "body": body, "link": link}
	if userID != nil {
		args["user_id"] = userID.String()
	}
	res, err := s.execute(ctx, actor, notificationsapi.OperatorBroadcast, args, "")
	if err != nil {
		return 0, err
	}
	n, _ := res["recipients"].(int64)
	return n, nil
}

func (s *Service) ListAuditLog(ctx context.Context, pageSize int32, token string) ([]domain.AuditEntry, *pagination.Cursor, error) {
	after, err := pagination.Decode(token, AuditSortToken)
	if err != nil {
		return nil, nil, sharederrors.Validation("admin.ListAuditLog", "invalid page token")
	}
	return s.d.Audit.List(ctx, int(pagination.ClampLimit(pageSize)), after)
}
