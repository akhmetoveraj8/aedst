package events

import (
	"context"

	"github.com/jackc/pgx/v5"

	"github.com/aedst/server/internal/shared/ids"
)

// Payload is an integration event's payload type. It declares the event type and
// version it is published as, so a producer cannot send a payload under the
// wrong name or version: the pair lives next to the struct in the producer's
// api/events.go, where its consumers read it too.
//
//	func (TaskCompletedEvent) EventType() string    { return TaskCompletedEventType }
//	func (TaskCompletedEvent) EventVersion() uint32 { return TaskCompletedEventVersion }
type Payload interface {
	EventType() string
	EventVersion() uint32
}

// Publish records payload as the event its type declares, inside tx, atomically
// with the state change that produced it (Publisher.Publish). Producers in
// internal/modules publish only through it (architecturetest).
//
// Every call mints a new event id. A command that is retried and runs its
// producing path again therefore publishes a second, distinct event; the
// (consumer, event id) unique key of a delivery does NOT absorb that. What
// prevents it is the producer: guard the transition in SQL (UPDATE ... WHERE
// status <> 'done' RETURNING ...; no row, no event) or make the command
// idempotent (platform/idempotency) so the retry never reaches Publish.
func Publish[P Payload](ctx context.Context, p Publisher, tx pgx.Tx, partitionKey ids.ID, payload P) (ids.ID, error) {
	return p.Publish(ctx, tx, payload.EventType(), payload.EventVersion(), partitionKey, payload)
}
