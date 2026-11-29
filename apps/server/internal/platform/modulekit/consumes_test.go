package modulekit

import (
	"context"
	"slices"
	"testing"

	"github.com/aedst/server/internal/platform/events"
)

func consumingRegistry() map[string]Module {
	return map[string]Module{
		"tasks":         {Name: "tasks"},
		"notifications": {Name: "notifications", Consumes: []Consume{{EventType: "tasks.v1.TaskCompleted", Consumer: "notifications.task_completed"}}},
		"search":        {Name: "search", Consumes: []Consume{{EventType: "tasks.v1.TaskCompleted", Consumer: "search.task_completed"}, {EventType: "media.v1.MediaReady", Consumer: "search.media_ready"}}},
	}
}

// The producer process hosts only tasks: it must still insert a delivery for
// every consumer in the units it does not host, or those events are lost.
func TestPlan_NotHostedConsumersGoIntoTheCatalog(t *testing.T) {
	plan, err := selectUnits(consumingRegistry(), []string{"tasks"}, nil)
	if err != nil {
		t.Fatal(err)
	}
	reg := events.NewRegistry()
	plan.RegisterRemoteConsumers(reg)
	got := reg.Consumers("tasks.v1.TaskCompleted")
	if !slices.Equal(got, []string{"notifications.task_completed", "search.task_completed"}) {
		t.Fatalf("catalog for TaskCompleted = %v, want both remote consumers", got)
	}
	if got := reg.Consumers("media.v1.MediaReady"); !slices.Equal(got, []string{"search.media_ready"}) {
		t.Fatalf("catalog for MediaReady = %v", got)
	}
	if len(plan.ConsumingUnits()) != 0 {
		t.Fatalf("ConsumingUnits = %v, want none: tasks subscribes to nothing", plan.ConsumingUnits())
	}
}

// A hosted unit's consumers are registered by its own Setup, so they must not
// also be catalogued as remote (that would panic as a duplicate consumer).
func TestPlan_HostedConsumersAreNotCataloguedAsRemote(t *testing.T) {
	plan, err := selectUnits(consumingRegistry(), []string{"tasks", "notifications"}, nil)
	if err != nil {
		t.Fatal(err)
	}
	reg := events.NewRegistry()
	reg.Subscribe("tasks.v1.TaskCompleted", "notifications.task_completed", func(context.Context, events.Event) error { return nil })
	plan.RegisterRemoteConsumers(reg) // panics on a duplicate
	if got := reg.Consumers("tasks.v1.TaskCompleted"); !slices.Equal(got, []string{"notifications.task_completed", "search.task_completed"}) {
		t.Fatalf("Consumers = %v", got)
	}
	if got := plan.ConsumingUnits(); !slices.Equal(got, []string{"notifications"}) {
		t.Fatalf("ConsumingUnits = %v, want [notifications]", got)
	}
}

func TestPlan_TheMonolithHasNoRemoteConsumers(t *testing.T) {
	plan, err := selectUnits(consumingRegistry(), nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	if len(plan.Others) != 0 {
		t.Fatalf("Others = %v, want none", plan.Others)
	}
	if got := plan.ConsumingUnits(); !slices.Equal(got, []string{"notifications", "search"}) {
		t.Fatalf("ConsumingUnits = %v, want both consumers (their event queues are worked)", got)
	}
}

// A producer process on its own database forwards a unit's events over the network:
// the unit's consumers are catalogued as forwarded, the others stay remote.
func TestPlan_RegisterConsumersForwardsUnitsWithTheirOwnDatabase(t *testing.T) {
	plan, err := selectUnits(consumingRegistry(), []string{"tasks"}, nil)
	if err != nil {
		t.Fatal(err)
	}
	reg := events.NewRegistry()
	if err := plan.RegisterConsumers(reg, map[string]string{"notifications": "https://n.internal"}); err != nil {
		t.Fatal(err)
	}
	if got := reg.Consumers("tasks.v1.TaskCompleted"); !slices.Equal(got, []string{"notifications.task_completed", "search.task_completed"}) {
		t.Fatalf("Consumers = %v", got)
	}
}

func TestPlan_RegisterConsumersRejectsBadForwardTargets(t *testing.T) {
	plan, err := selectUnits(consumingRegistry(), []string{"tasks", "notifications"}, nil)
	if err != nil {
		t.Fatal(err)
	}
	if err := plan.RegisterConsumers(events.NewRegistry(), map[string]string{"notifications": "https://n"}); err == nil {
		t.Fatal("forwarding a unit this process hosts must fail: it is delivered locally")
	}
	if err := plan.RegisterConsumers(events.NewRegistry(), map[string]string{"nope": "https://n"}); err == nil {
		t.Fatal("forwarding to an unregistered unit must fail (a typo would silently drop events)")
	}
}

func TestPlan_VerifySubscriptionsRejectsUndeclaredConsumers(t *testing.T) {
	plan, err := selectUnits(consumingRegistry(), []string{"notifications"}, nil)
	if err != nil {
		t.Fatal(err)
	}
	reg := events.NewRegistry()
	noop := func(context.Context, events.Event) error { return nil }
	reg.Subscribe("tasks.v1.TaskCompleted", "notifications.task_completed", noop)
	reg.Subscribe("x.v1.Y", "bridge.y", noop) // belongs to no unit: not checked
	if err := plan.VerifySubscriptions(reg); err != nil {
		t.Fatalf("a declared subscription was rejected: %v", err)
	}
	reg.Subscribe("media.v1.MediaReady", "notifications.media_ready", noop)
	if err := plan.VerifySubscriptions(reg); err == nil {
		t.Fatal("an undeclared subscription of a hosted unit must fail startup")
	}
}
