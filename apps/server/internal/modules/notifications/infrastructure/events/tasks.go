// Package events subscribes the notifications module to integration events
// published by other modules. It depends on a publisher module only through
// that module's api/ package (the event contract), never its internals.
// Each projection runs as a River delivery job (platform/events) and applies its
// effect in one transaction on the jobs pool, so the notification and its push job
// commit together; a redelivered event changes nothing (UNIQUE source_event_id).
package events

import (
	"context"
	"encoding/json"
	"fmt"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	mediaapi "github.com/aedst/server/internal/modules/media/api"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"

	"github.com/aedst/server/internal/modules/notifications/domain"
	"github.com/aedst/server/internal/platform/database"
	"github.com/aedst/server/internal/platform/events"
	"github.com/aedst/server/internal/shared/ids"
)

// Inserter stores a notification inside the consumer transaction. Satisfied by
// the module's postgres repository.
type Inserter interface {
	InsertTx(ctx context.Context, tx pgx.Tx, n domain.Notification) error
}

// deps are what the projections need once the module is set up: the jobs pool
// their transactions run on and the repository they write through.
type deps struct {
	pool *pgxpool.Pool
	repo Inserter
}

// bindings is the module's one declaration of what it consumes. Consumes (the
// module's static catalog, modulekit.Module.Consumes) and Subscribe both read
// it. Consumer names are the River delivery job argument: stable across
// deploys, renaming one strands its queued jobs.
var bindings = events.Bindings[deps]{
	{EventType: tasksapi.TaskCompletedEventType, Consumer: "notifications.task_completed", Handle: inTx(taskCompleted)},
	{EventType: tasksapi.TaskDueSoonEventType, Consumer: "notifications.task_due_soon", Handle: inTx(taskDueSoon)},
	{EventType: mediaapi.MediaReadyEventType, Consumer: "notifications.media_ready", Handle: inTx(mediaReady)},
}

// Consumes is the module's static subscription catalog.
func Consumes() []events.Subscription { return bindings.Subscriptions() }

// Subscribe registers every projection of this module on registry.
func Subscribe(registry *events.Registry, pool *pgxpool.Pool, repo Inserter) {
	bindings.Subscribe(registry, deps{pool: pool, repo: repo})
}

func taskCompleted(ctx context.Context, tx pgx.Tx, repo Inserter, eventID ids.ID, payload []byte) error {
	var evt tasksapi.TaskCompletedEvent
	userID, taskID, err := decode(payload, &evt, tasksapi.TaskCompletedEventType, func() (string, string) { return evt.UserID, evt.TaskID })
	if err != nil {
		return err
	}
	return repo.InsertTx(ctx, tx, domain.NewTaskCompleted(userID, eventID, taskID, evt.Title, evt.CompletedAt))
}

func taskDueSoon(ctx context.Context, tx pgx.Tx, repo Inserter, eventID ids.ID, payload []byte) error {
	var evt tasksapi.TaskDueSoonEvent
	userID, taskID, err := decode(payload, &evt, tasksapi.TaskDueSoonEventType, func() (string, string) { return evt.UserID, evt.TaskID })
	if err != nil {
		return err
	}
	createdAt := evt.OccurredAt
	if createdAt.IsZero() {
		createdAt = evt.DueDate
	}
	return repo.InsertTx(ctx, tx, domain.NewTaskDueSoon(userID, eventID, taskID, evt.Title, evt.DueDate, createdAt))
}

func mediaReady(ctx context.Context, tx pgx.Tx, repo Inserter, eventID ids.ID, payload []byte) error {
	var evt mediaapi.MediaReadyEvent
	userID, mediaID, err := decode(payload, &evt, mediaapi.MediaReadyEventType, func() (string, string) { return evt.UserID, evt.MediaID })
	if err != nil {
		return err
	}
	return repo.InsertTx(ctx, tx, domain.NewMediaReady(userID, eventID, mediaID, evt.Filename, evt.ReadyAt))
}

// txHandler applies one event inside tx. It must be idempotent in the event id:
// River delivers at-least-once.
type txHandler func(ctx context.Context, tx pgx.Tx, repo Inserter, eventID ids.ID, payload []byte) error

// inTx runs handle in one transaction on the jobs pool, so the notification and
// its push job commit together.
func inTx(handle txHandler) func(deps) events.Handler {
	return func(d deps) events.Handler {
		return func(ctx context.Context, e events.Event) error {
			return database.WithTx(ctx, d.pool, func(ctx context.Context, tx pgx.Tx) error {
				return handle(ctx, tx, d.repo, e.ID, e.Payload)
			})
		}
	}
}

// decode unmarshals payload into evt and parses the (user, subject) ids that
// fields returns. A malformed payload fails the delivery (retried, then
// discarded by River) instead of being silently dropped.
func decode(payload []byte, evt any, eventType string, fields func() (string, string)) (ids.ID, ids.ID, error) {
	if err := json.Unmarshal(payload, evt); err != nil {
		return ids.Nil, ids.Nil, fmt.Errorf("decode %s: %w", eventType, err)
	}
	rawUser, rawSubject := fields()
	userID, err := ids.Parse(rawUser)
	if err != nil {
		return ids.Nil, ids.Nil, fmt.Errorf("decode %s: user_id: %w", eventType, err)
	}
	subject, err := ids.Parse(rawSubject)
	if err != nil {
		return ids.Nil, ids.Nil, fmt.Errorf("decode %s: subject id: %w", eventType, err)
	}
	return userID, subject, nil
}
