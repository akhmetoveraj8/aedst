package application_test

import (
	"context"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/aedst/server/internal/modules/admin/application"
	"github.com/aedst/server/internal/modules/admin/domain"
	notificationsapi "github.com/aedst/server/internal/modules/notifications/api"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
	"github.com/aedst/server/internal/shared/pagination"
	sharedtime "github.com/aedst/server/internal/shared/time"
)

// tx records whether the work committed: Run "rolls back" (drops the audit
// entries written inside it) when fn fails.
type tx struct {
	audit     *audit
	committed int
}

func (t *tx) Run(ctx context.Context, fn func(context.Context, pgx.Tx) error) error {
	before := len(t.audit.entries)
	if err := fn(ctx, nil); err != nil {
		t.audit.entries = t.audit.entries[:before]
		return err
	}
	t.committed++
	return nil
}

type audit struct {
	entries []domain.AuditEntry
	results []map[string]any
}

func (a *audit) InsertTx(_ context.Context, _ pgx.Tx, e domain.AuditEntry) error {
	a.entries = append(a.entries, e)
	return nil
}

func (a *audit) List(context.Context, int, *pagination.Cursor) ([]domain.AuditEntry, *pagination.Cursor, error) {
	return a.entries, nil, nil
}

type tasks struct{}

func (tasks) ListAllTasks(context.Context, *ids.ID, string, int32, *pagination.Cursor) (tasksapi.ListResult, error) {
	return tasksapi.ListResult{}, nil
}

func (tasks) Stats(context.Context) (tasksapi.AdminStats, error) {
	return tasksapi.AdminStats{Total: 10, Done: 4, Overdue: 1}, nil
}

type devices struct{}

func (devices) CountActiveDevices(context.Context) (int64, error) { return 5, nil }

type platform struct{}

func (platform) JobLag(context.Context) (time.Duration, error) { return 2 * time.Second, nil }
func (platform) PendingJobs(context.Context) (int64, error)    { return 7, nil }

// owner is a fake owning module: its commands record what they were asked and
// return what a real owner would. sameDB says whether it shares admin's database.
type owner struct {
	sameDB      bool
	err         error
	taskOwner   ids.ID
	inTx        []operator.Invocation
	applied     []operator.Invocation
	keys        []string
	unavailable error
}

func (o *owner) effect(inv operator.Invocation, res operator.Result) (operator.Result, error) {
	if o.err != nil {
		return nil, o.err
	}
	return res, nil
}

// commands offers "task.delete" and "notification.broadcast" with the argument
// handling of the real owners (tasks/module, notifications/module operator.go).
func (o *owner) commands(unit string) *operator.Registry {
	r := operator.NewRegistry()
	r.Register(operator.Command{
		Action: tasksapi.OperatorDeleteTask, Unit: unit, ReasonRequired: true,
		Prepare: func(a operator.Args) (operator.Invocation, error) {
			id, err := ids.Parse(a.String("task_id"))
			if err != nil {
				return operator.Invocation{}, sharederrors.Validation("t", "task_id")
			}
			return operator.Invocation{Target: operator.Target{Kind: "task", ID: id.String()}, Args: operator.Args{}}, nil
		},
		InTx: func(_ context.Context, _ pgx.Tx, inv operator.Invocation) (operator.Result, error) {
			o.inTx = append(o.inTx, inv)
			return o.effect(inv, operator.Result{"owner_id": o.taskOwner.String()})
		},
		Apply: func(_ context.Context, key string, inv operator.Invocation) (operator.Result, error) {
			o.keys, o.applied = append(o.keys, key), append(o.applied, inv)
			return o.effect(inv, operator.Result{"owner_id": o.taskOwner.String()})
		},
		Available: func() error { return o.unavailable },
	})
	r.Register(operator.Command{
		Action: notificationsapi.OperatorBroadcast, Unit: unit,
		Prepare: func(a operator.Args) (operator.Invocation, error) {
			b := notificationsapi.Broadcast{Title: a.String("title"), Body: a.String("body"), Link: a.String("link")}
			if err := b.Validate(); err != nil {
				return operator.Invocation{}, err
			}
			target := operator.Target{Kind: "all_users"}
			if u := a.String("user_id"); u != "" {
				target = operator.Target{Kind: "user", ID: u}
			}
			return operator.Invocation{Target: target, Args: operator.Args{"title": b.Title, "body": b.Body, "link": b.Link}}, nil
		},
		InTx: func(_ context.Context, _ pgx.Tx, inv operator.Invocation) (operator.Result, error) {
			o.inTx = append(o.inTx, inv)
			return o.effect(inv, operator.Result{"recipients": int64(3)})
		},
		Apply: func(_ context.Context, key string, inv operator.Invocation) (operator.Result, error) {
			o.keys, o.applied = append(o.keys, key), append(o.applied, inv)
			return o.effect(inv, operator.Result{"recipients": int64(9)})
		},
	})
	return r
}

type queue struct{ enqueued []ids.ID }

func (q *queue) EnqueueApplyTx(_ context.Context, _ pgx.Tx, id ids.ID) error {
	q.enqueued = append(q.enqueued, id)
	return nil
}

type fixture struct {
	svc   *application.Service
	audit *audit
	tx    *tx
	queue *queue
	owner *owner
	reg   *operator.Registry
}

func setup(sameDB bool) fixture {
	a, q, o := &audit{}, &queue{}, &owner{sameDB: sameDB, taskOwner: ids.New()}
	t := &tx{audit: a}
	reg := o.commands("owner")
	svc := application.NewService(application.Deps{
		Tasks: tasks{}, Devices: devices{}, Platform: platform{}, Audit: a, Tx: t, Queue: q,
		Commands: reg, SameDatabase: func(unit string) bool { return unit == "owner" && o.sameDB },
		Clock: sharedtime.Fixed{At: time.Now()},
	})
	reg.UseAuditor(svc)
	return fixture{svc: svc, audit: a, tx: t, queue: q, owner: o, reg: reg}
}

func TestDeleteTask_AuditsInTheSameTransaction(t *testing.T) {
	f := setup(true)
	actor := domain.Actor{UserID: ids.New(), Subject: "op"}
	task := ids.New()

	if err := f.svc.DeleteTask(context.Background(), actor, task, "x"); sharederrors.KindOf(err) != sharederrors.KindValidation {
		t.Fatalf("short reason: %v", err)
	}
	if err := f.svc.DeleteTask(context.Background(), actor, task, " spam report #42 "); err != nil {
		t.Fatal(err)
	}
	if f.tx.committed != 1 || len(f.audit.entries) != 1 || len(f.owner.inTx) != 1 || len(f.owner.applied) != 0 {
		t.Fatalf("committed %d, entries %d, inTx %d, applied %d", f.tx.committed, len(f.audit.entries), len(f.owner.inTx), len(f.owner.applied))
	}
	e := f.audit.entries[0]
	if e.Action != tasksapi.OperatorDeleteTask || e.TargetKind != "task" || e.TargetID != task.String() || e.Reason != "spam report #42" || e.Actor != actor || e.Metadata["owner_id"] != f.owner.taskOwner.String() {
		t.Errorf("entry = %+v", e)
	}

	f.owner.err = sharederrors.NotFound("x", "task not found")
	if err := f.svc.DeleteTask(context.Background(), actor, task, "again please"); sharederrors.KindOf(err) != sharederrors.KindNotFound || len(f.audit.entries) != 1 {
		t.Errorf("a failed delete must not leave an audit entry: %v, %d entries", err, len(f.audit.entries))
	}
}

func TestBroadcast_GoesThroughTheOwnersCommandAndIsAudited(t *testing.T) {
	f := setup(true)
	user := ids.New()
	got, err := f.svc.BroadcastNotification(context.Background(), domain.Actor{UserID: ids.New()}, &user, "Maintenance", "tonight", "/status")
	if err != nil || got != 3 || len(f.owner.inTx) != 1 || f.owner.inTx[0].Args.String("link") != "/status" {
		t.Fatalf("Broadcast = %d, %v (owner saw %+v)", got, err, f.owner.inTx)
	}
	e := f.audit.entries[0]
	if len(f.audit.entries) != 1 || e.TargetKind != "user" || e.TargetID != user.String() || e.Metadata["recipients"] != int64(3) || e.Metadata["title"] != "Maintenance" {
		t.Errorf("audit = %+v", f.audit.entries)
	}
	if _, err := f.svc.BroadcastNotification(context.Background(), domain.Actor{}, nil, "", "", ""); err == nil || len(f.audit.entries) != 1 {
		t.Errorf("an invalid broadcast must fail and leave no entry")
	}
}

// An owner's own operator RPC runs its command through the registry: admin audits
// it exactly like its own RPCs, without knowing the command.
func TestRegistryRun_AuditsAnOwnersCommandThroughAdmin(t *testing.T) {
	f := setup(true)
	if _, err := f.reg.Run(context.Background(), operator.Actor{UserID: ids.New()}, tasksapi.OperatorDeleteTask, operator.Args{"task_id": ids.New().String()}, "duplicate of #12"); err != nil {
		t.Fatal(err)
	}
	if len(f.audit.entries) != 1 || len(f.owner.inTx) != 1 {
		t.Fatalf("entries %d, effects %d: want both", len(f.audit.entries), len(f.owner.inTx))
	}
	if _, err := f.reg.Run(context.Background(), operator.Actor{}, "nobody.offers_this", nil, ""); sharederrors.KindOf(err) != sharederrors.KindFailedPrecondition {
		t.Fatalf("an unknown command: %v, want FailedPrecondition", err)
	}
	if _, err := operator.NewRegistry().Run(context.Background(), operator.Actor{}, "x", nil, ""); err == nil {
		t.Fatal("without a registered command or an auditor nothing may run")
	}
}

func TestOverview(t *testing.T) {
	f := setup(true)
	o, err := f.svc.GetOverview(context.Background())
	if err != nil || o.TasksTotal != 10 || o.PushDevices != 5 || o.JobLagSeconds != 2 || o.JobsPending != 7 {
		t.Fatalf("overview = %+v, %v", o, err)
	}
	if _, err := f.svc.ListTasks(context.Background(), nil, "", 10, "garbage"); sharederrors.KindOf(err) != sharederrors.KindValidation {
		t.Errorf("bad token: %v", err)
	}
}
