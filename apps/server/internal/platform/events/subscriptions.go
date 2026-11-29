package events

import "sort"

// Subscription is the static half of a consumer: which event type it takes and
// its stable consumer name "<unit>.<name>" (stored in job args, never renamed).
// A unit's subscriptions are known without running it, so a process that does
// not host the unit still inserts its deliveries (modulekit.Module.Consumes).
type Subscription struct {
	EventType string
	Consumer  string
}

// Binding is a Subscription plus the handler built from the consumer's
// dependencies D (pools, repositories) once the unit is set up.
type Binding[D any] struct {
	Subscription
	Handle func(deps D) Handler
}

// Bindings is a unit's ONE declaration of what it consumes. Subscriptions feeds
// the unit's static catalog (Module.Consumes) and Subscribe registers exactly the
// same pairs, so the two cannot drift; architecturetest forbids subscribing
// outside a Bindings table.
type Bindings[D any] []Binding[D]

// Subscriptions returns the declared pairs, in declaration order.
func (b Bindings[D]) Subscriptions() []Subscription {
	out := make([]Subscription, len(b))
	for i, x := range b {
		out[i] = x.Subscription
	}
	return out
}

// EventTypes returns the declared event types, in declaration order.
func (b Bindings[D]) EventTypes() []string {
	out := make([]string, len(b))
	for i, x := range b {
		out[i] = x.EventType
	}
	return out
}

// Subscribe registers every binding on r with handlers built from deps. It
// panics like Registry.Subscribe on a duplicate consumer or a nil handler.
func (b Bindings[D]) Subscribe(r *Registry, deps D) {
	for _, x := range b {
		if x.Handle == nil {
			panic("events: binding " + x.Consumer + " has no Handle")
		}
		r.Subscribe(x.EventType, x.Consumer, x.Handle(deps))
	}
}

// Hosted returns the subscriptions this process runs a handler for, sorted by
// consumer name (startup checks them against the units' declarations).
func (r *Registry) Hosted() []Subscription {
	r.mu.RLock()
	defer r.mu.RUnlock()
	var out []Subscription
	for _, c := range r.consumers {
		if c.handle != nil {
			out = append(out, Subscription{EventType: c.eventType, Consumer: c.name})
		}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Consumer < out[j].Consumer })
	return out
}
