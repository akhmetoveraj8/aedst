package application_test

import (
	"context"
	"errors"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/aedst/server/internal/modules/admin/application"
	"github.com/aedst/server/internal/modules/admin/domain"
	notificationsapi "github.com/aedst/server/internal/modules/notifications/api"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
	sharedtime "github.com/aedst/server/internal/shared/time"
)

// The audit store of the audit-first path, extending the fake of service_test.go.
// Not integration-tested: the SQL (InsertPendingAuditEntry, ResolveAuditEntry) and the
// database trigger need Postgres; these tests pin the application behaviour only.

func (a *audit) InsertPendingTx(_ context.Context, _ pgx.Tx, e domain.AuditEntry) error {
	e.State = domain.StatePending
	a.entries = append(a.entries, e)
	return nil
}

func (a *audit) Get(_ context.Context, id ids.ID) (domain.AuditEntry, error) {
	for _, e := range a.entries {
		if e.ID == id {
			return e, nil
		}
	}
	return domain.AuditEntry{}, sharederrors.NotFound("test", "no entry")
}

func (a *audit) Resolve(_ context.Context, id ids.ID, state domain.State, failure string, result map[string]any, _ time.Time) (bool, error) {
	for i, e := range a.entries {
		if e.ID == id && e.State == domain.StatePending {
			a.entries[i].State, a.entries[i].Failure = state, failure
			a.results = append(a.results, result)
			return true, nil
		}
	}
	return false, nil
}

// An owner on another database (or in another process): no shared transaction.
func TestDeleteTask_AuditFirstWritesPendingEntryAndJobTogether(t *testing.T) {
	f := setup(false)
	task := ids.New()

	if err := f.svc.DeleteTask(context.Background(), domain.Actor{UserID: ids.New()}, task, "spam report #42"); err != nil {
		t.Fatal(err)
	}
	if len(f.audit.entries) != 1 || f.audit.entries[0].State != domain.StatePending || f.audit.entries[0].TargetID != task.String() {
		t.Fatalf("entries = %+v, want one pending entry for the task", f.audit.entries)
	}
	if len(f.queue.enqueued) != 1 || f.queue.enqueued[0] != f.audit.entries[0].ID {
		t.Fatalf("enqueued = %v, want the entry's id", f.queue.enqueued)
	}
	if len(f.owner.inTx) != 0 || len(f.owner.applied) != 0 {
		t.Fatal("nothing is performed before the job runs")
	}
}

func TestDeleteTask_AuditFirstRefusesWhenTheOwnerCannotAct(t *testing.T) {
	f := setup(false)
	f.owner.unavailable = sharederrors.FailedPrecondition("remote", "no service identity")
	err := f.svc.DeleteTask(context.Background(), domain.Actor{}, ids.New(), "spam report #42")
	if sharederrors.KindOf(err) != sharederrors.KindFailedPrecondition {
		t.Fatalf("err = %v, want FailedPrecondition", err)
	}
	if len(f.audit.entries) != 0 || len(f.queue.enqueued) != 0 {
		t.Fatalf("an action that cannot be applied was queued: %+v", f.audit.entries)
	}
}

func TestBroadcast_AuditFirstValidatesBeforeQueueing(t *testing.T) {
	f := setup(false)
	if _, err := f.svc.BroadcastNotification(context.Background(), domain.Actor{}, nil, "  ", "b", ""); sharederrors.KindOf(err) != sharederrors.KindValidation {
		t.Fatalf("err = %v, want Validation", err)
	}
	if len(f.audit.entries) != 0 {
		t.Fatal("an invalid message was queued")
	}
	n, err := f.svc.BroadcastNotification(context.Background(), domain.Actor{}, nil, " Maintenance ", "tonight", "/status")
	if err != nil || n != 0 {
		t.Fatalf("BroadcastNotification = %d, %v; want 0 recipients (unknown until applied)", n, err)
	}
	if len(f.audit.entries) != 1 || f.audit.entries[0].Metadata["title"] != "Maintenance" || len(f.queue.enqueued) != 1 {
		t.Fatalf("entries = %+v, enqueued = %v", f.audit.entries, f.queue.enqueued)
	}
}

func applierFor(f fixture) *application.Applier {
	return application.NewApplier(f.audit, f.reg, sharedtime.Fixed{At: time.Now()})
}

func pendingDelete(a *audit) ids.ID {
	e := domain.AuditEntry{ID: ids.New(), Action: tasksapi.OperatorDeleteTask, TargetKind: "task", TargetID: ids.New().String(), State: domain.StatePending, Metadata: map[string]any{}}
	a.entries = append(a.entries, e)
	return e.ID
}

func TestApply_AppliesWithTheEntryIDAsIdempotencyKey(t *testing.T) {
	f := setup(false)
	id := pendingDelete(f.audit)

	if err := applierFor(f).Apply(context.Background(), id, false); err != nil {
		t.Fatal(err)
	}
	if f.audit.entries[0].State != domain.StateApplied || len(f.owner.keys) != 1 || f.owner.keys[0] != id.String() {
		t.Fatalf("state %s, keys %v; want applied with key %s", f.audit.entries[0].State, f.owner.keys, id)
	}
	if f.audit.results[0]["owner_id"] != f.owner.taskOwner.String() {
		t.Errorf("result = %v", f.audit.results[0])
	}

	// A redelivered job finds it resolved and does nothing.
	if err := applierFor(f).Apply(context.Background(), id, false); err != nil || len(f.owner.keys) != 1 {
		t.Fatalf("redelivery: err %v, calls %d; want a no-op", err, len(f.owner.keys))
	}
}

func TestApply_PermanentErrorFailsTheEntryAndStopsRetrying(t *testing.T) {
	f := setup(false)
	f.owner.err = sharederrors.NotFound("tasks", "task not found")
	id := pendingDelete(f.audit)

	if err := applierFor(f).Apply(context.Background(), id, false); err != nil {
		t.Fatalf("a permanent failure must not be retried, got %v", err)
	}
	if f.audit.entries[0].State != domain.StateFailed || f.audit.entries[0].Failure != "task not found" {
		t.Fatalf("entry = %+v", f.audit.entries[0])
	}
}

func TestApply_TransientErrorRetriesThenGivesUpOnTheLastAttempt(t *testing.T) {
	f := setup(false)
	f.owner.err = sharederrors.Wrap("tasks", errors.New("connection refused"))
	id := pendingDelete(f.audit)

	if err := applierFor(f).Apply(context.Background(), id, false); err == nil {
		t.Fatal("a transient failure must be returned so River retries")
	}
	if f.audit.entries[0].State != domain.StatePending {
		t.Fatalf("state = %s, want it still pending", f.audit.entries[0].State)
	}
	if err := applierFor(f).Apply(context.Background(), id, true); err != nil {
		t.Fatalf("the last attempt resolves instead of retrying, got %v", err)
	}
	if f.audit.entries[0].State != domain.StateFailed {
		t.Fatalf("state = %s, want failed after the last attempt", f.audit.entries[0].State)
	}
}

// An entry written before a restart carries everything Apply needs: the target
// and, in its metadata, the normalized arguments.
func TestApply_BroadcastSendsTheStoredMessage(t *testing.T) {
	f := setup(false)
	e := domain.AuditEntry{
		ID: ids.New(), Action: notificationsapi.OperatorBroadcast, TargetKind: "all_users", State: domain.StatePending,
		Metadata: map[string]any{"title": "Maintenance", "body": "tonight", "link": "/status"},
	}
	f.audit.entries = append(f.audit.entries, e)

	if err := applierFor(f).Apply(context.Background(), e.ID, false); err != nil {
		t.Fatal(err)
	}
	got := f.owner.applied[0]
	if len(f.owner.applied) != 1 || got.Args.String("title") != "Maintenance" || got.Args.String("link") != "/status" || got.Target.Kind != "all_users" || f.owner.keys[0] != e.ID.String() {
		t.Fatalf("applied %+v with keys %v", f.owner.applied, f.owner.keys)
	}
	if f.audit.entries[0].State != domain.StateApplied || f.audit.results[0]["recipients"] != int64(9) {
		t.Fatalf("entry %+v, results %v", f.audit.entries[0], f.audit.results)
	}
}

func TestApply_MissingEntryAndUnknownActionAreNotRetried(t *testing.T) {
	f := setup(false)
	if err := applierFor(f).Apply(context.Background(), ids.New(), false); err != nil {
		t.Fatalf("a purged entry: %v", err)
	}
	f.audit.entries = append(f.audit.entries, domain.AuditEntry{ID: ids.New(), Action: "mystery", State: domain.StatePending})
	if err := applierFor(f).Apply(context.Background(), f.audit.entries[0].ID, false); err != nil {
		t.Fatalf("an unknown action: %v", err)
	}
	if f.audit.entries[0].State != domain.StateFailed {
		t.Fatalf("state = %s, want failed", f.audit.entries[0].State)
	}
}
