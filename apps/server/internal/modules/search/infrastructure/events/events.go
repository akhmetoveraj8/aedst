// Package events builds the search projection from other modules'
// integration events (tasks, media), each applied as a River delivery job
// (platform/events) in a transaction on the jobs pool. Publishers are reached only through their
// api/ packages; ordering is handled by version (newest wins, tombstones).
package events

import (
	"context"
	"encoding/json"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	mediaapi "github.com/aedst/server/internal/modules/media/api"
	"github.com/aedst/server/internal/modules/search/domain"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	"github.com/aedst/server/internal/platform/database"
	"github.com/aedst/server/internal/platform/events"
	"github.com/aedst/server/internal/shared/ids"
)

// Projection is the write side of the search repository.
type Projection interface {
	Upsert(ctx context.Context, tx pgx.Tx, d domain.Document) error
	Tombstone(ctx context.Context, tx pgx.Tx, kind domain.Kind, entityID, ownerID ids.ID, version int, at time.Time) error
}

// deps are what the projections need once the module is set up.
type deps struct {
	pool *pgxpool.Pool
	proj Projection
}

// bindings is the module's one declaration of what it consumes: Consumes (the
// static catalog, modulekit.Module.Consumes) and Subscribe both read it.
// Consumer names are stored in job args: never rename one.
var bindings = events.Bindings[deps]{
	{EventType: tasksapi.TaskCreatedEventType, Consumer: "search.task_created", Handle: inTx(taskSnapshot)},
	{EventType: tasksapi.TaskUpdatedEventType, Consumer: "search.task_updated", Handle: inTx(taskSnapshot)},
	{EventType: tasksapi.TaskDeletedEventType, Consumer: "search.task_deleted", Handle: inTx(taskDeleted)},
	{EventType: mediaapi.MediaReadyEventType, Consumer: "search.media_ready", Handle: inTx(mediaReady)},
	{EventType: mediaapi.MediaDeletedEventType, Consumer: "search.media_deleted", Handle: inTx(mediaDeleted)},
}

// Consumes is the module's static subscription catalog.
func Consumes() []events.Subscription { return bindings.Subscriptions() }

// Subscribe registers the search projections on registry.
func Subscribe(registry *events.Registry, pool *pgxpool.Pool, proj Projection) {
	bindings.Subscribe(registry, deps{pool: pool, proj: proj})
}

func taskSnapshot(ctx context.Context, tx pgx.Tx, proj Projection, payload []byte) error {
	var evt tasksapi.TaskSnapshot
	if err := json.Unmarshal(payload, &evt); err != nil {
		return fmt.Errorf("decode task snapshot: %w", err)
	}
	taskID, owner, err := parseIDs(evt.TaskID, evt.UserID)
	if err != nil {
		return err
	}
	return proj.Upsert(ctx, tx, domain.Document{
		Kind: domain.KindTask, EntityID: taskID, OwnerID: owner,
		Title: evt.Title, Body: evt.Description, Link: "/tasks/" + taskID.String(),
		Version: evt.Version, UpdatedAt: evt.UpdatedAt,
	})
}

func taskDeleted(ctx context.Context, tx pgx.Tx, proj Projection, payload []byte) error {
	var evt tasksapi.TaskDeletedEvent
	if err := json.Unmarshal(payload, &evt); err != nil {
		return fmt.Errorf("decode %s: %w", tasksapi.TaskDeletedEventType, err)
	}
	taskID, owner, err := parseIDs(evt.TaskID, evt.UserID)
	if err != nil {
		return err
	}
	return proj.Tombstone(ctx, tx, domain.KindTask, taskID, owner, evt.Version, evt.DeletedAt)
}

func mediaReady(ctx context.Context, tx pgx.Tx, proj Projection, payload []byte) error {
	var evt mediaapi.MediaReadyEvent
	if err := json.Unmarshal(payload, &evt); err != nil {
		return fmt.Errorf("decode %s: %w", mediaapi.MediaReadyEventType, err)
	}
	mediaID, owner, err := parseIDs(evt.MediaID, evt.UserID)
	if err != nil {
		return err
	}
	return proj.Upsert(ctx, tx, domain.Document{
		Kind: domain.KindMedia, EntityID: mediaID, OwnerID: owner,
		Title: evt.Filename, Link: "/media/" + mediaID.String(),
		Version: evt.Version, UpdatedAt: evt.ReadyAt,
	})
}

func mediaDeleted(ctx context.Context, tx pgx.Tx, proj Projection, payload []byte) error {
	var evt mediaapi.MediaDeletedEvent
	if err := json.Unmarshal(payload, &evt); err != nil {
		return fmt.Errorf("decode %s: %w", mediaapi.MediaDeletedEventType, err)
	}
	mediaID, owner, err := parseIDs(evt.MediaID, evt.UserID)
	if err != nil {
		return err
	}
	return proj.Tombstone(ctx, tx, domain.KindMedia, mediaID, owner, evt.Version, evt.DeletedAt)
}

// txHandler applies one event inside tx. The projection is idempotent
// (version-guarded upsert / tombstone): River delivers at-least-once.
type txHandler func(ctx context.Context, tx pgx.Tx, proj Projection, payload []byte) error

// inTx runs handle in one transaction on the jobs pool.
func inTx(handle txHandler) func(deps) events.Handler {
	return func(d deps) events.Handler {
		return func(ctx context.Context, e events.Event) error {
			return database.WithTx(ctx, d.pool, func(ctx context.Context, tx pgx.Tx) error {
				return handle(ctx, tx, d.proj, e.Payload)
			})
		}
	}
}

func parseIDs(entity, owner string) (ids.ID, ids.ID, error) {
	e, err := ids.Parse(entity)
	if err != nil {
		return ids.Nil, ids.Nil, fmt.Errorf("entity id: %w", err)
	}
	o, err := ids.Parse(owner)
	if err != nil {
		return ids.Nil, ids.Nil, fmt.Errorf("owner id: %w", err)
	}
	return e, o, nil
}
