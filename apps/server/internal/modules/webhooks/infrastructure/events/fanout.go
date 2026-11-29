// Package events subscribes the webhooks module to the integration events it
// offers to endpoints. It depends on a publisher module only through that
// module's api/ package (the event type), never its internals.
//
// Each subscription is the fan-out of one event type: in one transaction on the
// jobs pool it writes one webhooks.deliveries row and one platform.webhook_delivery
// River job per active endpoint subscribed to the type. A redelivered event
// changes nothing: the row is UNIQUE on (endpoint, event id) and only endpoints
// whose row was inserted get a job. The payload is forwarded as published; this
// package never decodes it, so an event gaining a field needs no change here.
package events

import (
	"context"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/riverqueue/river"
	"github.com/riverqueue/river/rivertype"

	mediaapi "github.com/aedst/server/internal/modules/media/api"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	"github.com/aedst/server/internal/platform/events"
	"github.com/aedst/server/internal/platform/webhooks"
	"github.com/aedst/server/internal/shared/ids"
	sharedtime "github.com/aedst/server/internal/shared/time"
)

// Store is the part of the module's repository the fan-out writes through.
type Store interface {
	SubscribedEndpointIDs(ctx context.Context, tx pgx.Tx, eventType string) ([]ids.ID, error)
	InsertDeliveries(ctx context.Context, tx pgx.Tx, eventID ids.ID, eventType string, payload []byte, endpointIDs []ids.ID, now time.Time) ([]ids.ID, error)
}

// JobInserter enqueues the delivery jobs inside the fan-out transaction.
// Satisfied by the River client (platform/jobs.Client).
type JobInserter interface {
	InsertManyTx(ctx context.Context, tx pgx.Tx, params []river.InsertManyParams) ([]*rivertype.JobInsertResult, error)
}

// TxRunner runs fn in one transaction on the jobs pool (database.WithTx).
type TxRunner func(ctx context.Context, fn func(ctx context.Context, tx pgx.Tx) error) error

// deps are what the fan-out needs once the module is set up.
type deps struct {
	inTx  TxRunner
	store Store
	jobs  JobInserter
	clock sharedtime.Clock
}

// bindings is the module's one declaration of what it consumes: one fan-out
// consumer per event type offered to endpoints. Consumes (the module's static
// catalog), OfferedEventTypes and Subscribe all read it, so offering another
// event to webhooks is one line here. Consumer names are stored in job args:
// never rename one.
var bindings = events.Bindings[deps]{
	{EventType: tasksapi.TaskCreatedEventType, Consumer: "webhooks.fanout_task_created", Handle: fanOut},
	{EventType: tasksapi.TaskUpdatedEventType, Consumer: "webhooks.fanout_task_updated", Handle: fanOut},
	{EventType: tasksapi.TaskCompletedEventType, Consumer: "webhooks.fanout_task_completed", Handle: fanOut},
	{EventType: tasksapi.TaskDeletedEventType, Consumer: "webhooks.fanout_task_deleted", Handle: fanOut},
	{EventType: tasksapi.TaskDueSoonEventType, Consumer: "webhooks.fanout_task_due_soon", Handle: fanOut},
	{EventType: mediaapi.MediaReadyEventType, Consumer: "webhooks.fanout_media_ready", Handle: fanOut},
	{EventType: mediaapi.MediaDeletedEventType, Consumer: "webhooks.fanout_media_deleted", Handle: fanOut},
}

// Consumes is the module's static subscription catalog (modulekit.Module.Consumes).
func Consumes() []events.Subscription { return bindings.Subscriptions() }

// OfferedEventTypes are the event types an endpoint may subscribe to: exactly
// the ones the fan-out consumes.
func OfferedEventTypes() []string { return bindings.EventTypes() }

// Subscribe registers the fan-out for every event type offered to webhooks.
func Subscribe(registry *events.Registry, inTx TxRunner, store Store, jobs JobInserter, clock sharedtime.Clock) {
	bindings.Subscribe(registry, deps{inTx: inTx, store: store, jobs: jobs, clock: clock})
}

// fanOut is the handler of every subscription. It must be idempotent in the
// event id: River delivers at least once.
func fanOut(d deps) events.Handler {
	inTx, store, jobs, clock := d.inTx, d.store, d.jobs, d.clock
	return func(ctx context.Context, e events.Event) error {
		return inTx(ctx, func(ctx context.Context, tx pgx.Tx) error {
			endpoints, err := store.SubscribedEndpointIDs(ctx, tx, e.Type)
			if err != nil || len(endpoints) == 0 {
				return err
			}
			inserted, err := store.InsertDeliveries(ctx, tx, e.ID, e.Type, e.Payload, endpoints, clock.Now())
			if err != nil || len(inserted) == 0 {
				return err
			}
			params := make([]river.InsertManyParams, len(inserted))
			for i, endpointID := range inserted {
				params[i] = river.InsertManyParams{Args: webhooks.DeliveryArgs{
					EndpointID: endpointID.String(), EventID: e.ID.String(), EventType: e.Type, Payload: e.Payload,
				}}
			}
			if _, err := jobs.InsertManyTx(ctx, tx, params); err != nil {
				return fmt.Errorf("webhooks: enqueue deliveries of %s: %w", e.Type, err)
			}
			return nil
		})
	}
}
