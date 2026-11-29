// Package operator is the contract between the modules that own data and the
// one module that audits operator actions (admin).
//
// An owning module offers each operator mutation as a Command from its own
// module/ package (modulekit.Env.OfferOperatorCommand in Setup, and in its
// Remote hook for a process that reaches it over the network). The auditor
// (admin) installs itself with UseAuditor and runs every invocation through it:
//
//   - the owner shares the auditor's database: the audit entry and the effect
//     commit in ONE transaction (Command.InTx gets that transaction);
//   - otherwise (the owner is on its own database or in another process): the
//     audit-first path, a pending entry plus a job in one transaction, and the
//     job calls Command.Apply idempotently on the entry id.
//
// So adding an operator mutation is a Command in the owner (and an RPC on the
// owner's operator service, or a call from admin's existing RPC); the auditor's
// code does not change. Neither side imports the other: both depend on this
// package, the owner by offering, the auditor by running.
package operator

import (
	"context"
	"fmt"
	"maps"
	"slices"
	"sync"

	"github.com/jackc/pgx/v5"

	platformauth "github.com/aedst/server/internal/platform/auth"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
)

// Args are an invocation's arguments: JSON-safe values (strings, numbers,
// booleans), because a pending audit entry stores them and hands them back to
// Apply after a restart.
type Args map[string]any

// String returns the string argument key ("" when absent or not a string).
func (a Args) String(key string) string {
	s, _ := a[key].(string)
	return s
}

// Result is what the effect reports for the audit entry (merged into its
// metadata): an owner id, a recipient count.
type Result map[string]any

// Target is what an invocation acts on (admin.audit_log target_kind/target_id).
type Target struct {
	Kind string
	ID   string
}

// Invocation is a prepared call: the target and the normalized arguments.
type Invocation struct {
	Target Target
	Args   Args
}

// Actor is the operator who asked.
type Actor struct {
	UserID  ids.ID
	Subject string
	Issuer  string
}

// Command is one operator mutation an owning unit offers.
type Command struct {
	// Action is the audited action name ("task.delete"), stored in every audit
	// entry and used to find the command for a pending one: never rename it.
	Action string
	// Unit is the owning unit. modulekit.Env.OfferOperatorCommand sets it from the
	// offering module's own identity; it is never typed by hand.
	Unit string
	// ReasonRequired makes the auditor refuse an invocation without a reason.
	ReasonRequired bool
	// Prepare validates and normalizes the request before anything is written, on
	// both paths, so an invocation the owner would refuse is never audited.
	Prepare func(args Args) (Invocation, error)
	// InTx performs the effect in the audit entry's own transaction. Only an owner
	// hosted in this process sets it; it runs only when the owner shares the
	// auditor's database.
	InTx func(ctx context.Context, tx pgx.Tx, inv Invocation) (Result, error)
	// Apply performs the effect idempotently on key (the audit entry id): the
	// audit-first path. Required.
	Apply func(ctx context.Context, key string, inv Invocation) (Result, error)
	// Available, when set, reports whether Apply can run at all (a remote owner
	// needs a service identity); checked before a pending entry is written.
	Available func() error
}

// Auditor runs an invocation with its audit entry (implemented by admin).
type Auditor interface {
	Run(ctx context.Context, actor Actor, c Command, inv Invocation, reason string) (Result, error)
}

// Registry holds the commands of every unit this process knows and the auditor.
// One lives on modulekit.Platform.
type Registry struct {
	mu       sync.RWMutex
	commands map[string]Command
	auditor  Auditor
}

// NewRegistry returns an empty registry.
func NewRegistry() *Registry { return &Registry{commands: map[string]Command{}} }

// Register adds c. It panics on an incomplete command or a duplicate action: a
// wiring bug found at startup.
func (r *Registry) Register(c Command) {
	if c.Action == "" || c.Unit == "" || c.Prepare == nil || c.Apply == nil {
		panic(fmt.Sprintf("operator: command %q of unit %q needs Action, Unit, Prepare and Apply", c.Action, c.Unit))
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	if _, dup := r.commands[c.Action]; dup {
		panic("operator: command registered twice: " + c.Action)
	}
	r.commands[c.Action] = c
}

// Lookup returns the command for action.
func (r *Registry) Lookup(action string) (Command, bool) {
	r.mu.RLock()
	defer r.mu.RUnlock()
	c, ok := r.commands[action]
	return c, ok
}

// Actions returns the registered action names, sorted.
func (r *Registry) Actions() []string {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return slices.Sorted(maps.Keys(r.commands))
}

// UseAuditor installs the auditor (admin's Setup).
func (r *Registry) UseAuditor(a Auditor) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.auditor = a
}

// Run prepares and runs action through the auditor. Without an auditor in this
// process (admin is not hosted here) nothing is performed: an unaudited operator
// mutation does not exist.
func (r *Registry) Run(ctx context.Context, actor Actor, action string, args Args, reason string) (Result, error) {
	r.mu.RLock()
	c, ok := r.commands[action]
	auditor := r.auditor
	r.mu.RUnlock()
	if !ok {
		return nil, sharederrors.FailedPrecondition("operator.Run", fmt.Sprintf("no module offers the operator command %q in this process", action))
	}
	if auditor == nil {
		return nil, sharederrors.FailedPrecondition("operator.Run", "operator commands need the admin module in this process")
	}
	inv, err := c.Prepare(args)
	if err != nil {
		return nil, err
	}
	return auditor.Run(ctx, actor, c, inv, reason) //nolint:wrapcheck // the auditor's errors are already classified sharederrors values
}

// TokenSource returns a bearer token for a call that has no operator behind it
// (the audit-first job): the process's service identity (platform/serviceauth).
type TokenSource func(ctx context.Context) (string, error)

// AsService returns ctx carrying the service identity's token, for a remote
// Apply. Without a source it fails with FailedPrecondition, the error Available
// reports up front.
func AsService(ctx context.Context, token TokenSource) (context.Context, error) {
	if token == nil {
		return ctx, ErrNoServiceIdentity()
	}
	t, err := token(ctx)
	if err != nil {
		return ctx, sharederrors.Wrap("operator.identity", err)
	}
	return platformauth.WithBearer(ctx, t), nil
}

// ErrNoServiceIdentity is why a remote owner cannot apply an operator action.
func ErrNoServiceIdentity() error {
	return sharederrors.FailedPrecondition("operator.identity",
		"operator actions on a module that runs elsewhere need a service identity, which is not configured")
}
