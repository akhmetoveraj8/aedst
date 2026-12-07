package api_test

import (
	"bytes"
	"encoding/json"
	"testing"
	"time"

	"github.com/aedst/server/internal/modules/tasks/api"
	"github.com/aedst/server/internal/platform/events"
)

// Created and Updated wrap the snapshot so each names its own type; on the wire
// they must stay the flat snapshot every consumer decodes.
func TestSnapshotEventsAreTheFlatSnapshotOnTheWire(t *testing.T) {
	s := api.TaskSnapshot{TaskID: "t", UserID: "u", Title: "x", Status: "todo", CreatedAt: time.Unix(0, 0).UTC(), UpdatedAt: time.Unix(0, 0).UTC(), Version: 3}
	want, err := json.Marshal(s)
	if err != nil {
		t.Fatal(err)
	}
	for _, p := range []events.Payload{api.TaskCreatedEvent{TaskSnapshot: s}, api.TaskUpdatedEvent{TaskSnapshot: s}} {
		got, err := json.Marshal(p)
		if err != nil || !bytes.Equal(got, want) {
			t.Errorf("%s = %s, %v; want %s", p.EventType(), got, err, want)
		}
	}
}

func TestPayloadsDeclareTheirTypeAndVersion(t *testing.T) {
	for _, tc := range []struct {
		p       events.Payload
		typ     string
		version uint32
	}{
		{api.TaskCompletedEvent{}, api.TaskCompletedEventType, api.TaskCompletedEventVersion},
		{api.TaskCreatedEvent{}, api.TaskCreatedEventType, api.TaskCreatedEventVersion},
		{api.TaskUpdatedEvent{}, api.TaskUpdatedEventType, api.TaskUpdatedEventVersion},
		{api.TaskDeletedEvent{}, api.TaskDeletedEventType, api.TaskDeletedEventVersion},
		{api.TaskDueSoonEvent{}, api.TaskDueSoonEventType, api.TaskDueSoonEventVersion},
	} {
		if tc.p.EventType() != tc.typ || tc.p.EventVersion() != tc.version {
			t.Errorf("%T declares %s v%d, want %s v%d", tc.p, tc.p.EventType(), tc.p.EventVersion(), tc.typ, tc.version)
		}
	}
}
