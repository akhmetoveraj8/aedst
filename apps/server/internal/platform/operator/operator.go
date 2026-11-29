// Package operator is the contract between the modules that own data and the
// one module that audits operator actions (admin).
//
// An owning module offers each operator mutation as a Command from its own
// module/ package (modulekit.Env.OfferOperatorCommand in Setup, and in its
// Remote hook for a process that reaches it over the network). The auditor
// (admin) looks the command up (Registry.Lookup) and runs every invocation:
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
	"sync"

	"github.com/jackc/pgx/v5"

	platformauth "github.com/aedst/server/internal/platform/auth"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
)

// Args are an invocation's arguments: JSON-safe values (strings, numbers,
// booleans), because a pending audit entry stores them and hands them back to
// Apply after a restart. After that round trip a number is a float64 and a
// boolean a bool: read them with Int and Bool, never with a type assertion.
type Args map[string]any

// String returns the string argument key ("" when absent or not a string).
func (a Args) String(key string) string {
	s, _ := a[key].(string)
	return s
}

// Int returns the integer argument key (0 when absent or not a number), also
// after a JSON round trip turned it into a float64.
func (a Args) Int(key string) int64 {
	switch v := a[key].(type) {
	case int:
		return int64(v)
	case int64:
		return v
	case float64:
		return int64(v)
	default:
		return 0
	}
}

// Bool returns the boolean argument key (false when absent or not a bool).
func (a Args) Bool(key string) bool {
	b, _ := a[key].(bool)
	return b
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
	// AuditOmit names arguments kept out of the audit entry of an invocation
	// applied in the audit's own transaction (message bodies, links): data
	// minimization for rows kept for AEDST_RETENTION_AUDIT_DAYS. The audit-first
	// path still stores them in the pending entry, because its job needs them to
	// apply the effect.
	AuditOmit []string
	// Available, when set, reports whether Apply can run at all (a remote owner
	// needs a service identity); checked before a pending entry is written.
	Available func() error
}

// Registry holds the operator commands of every unit this process knows. The
// auditor (admin) looks a command up by action and runs it; nothing else runs a
// command, so an owner's own operator RPC (the audit-first job's target) is
// never audited twice.
// One lives on modulekit.Platform.
type Registry struct {
	mu       sync.RWMutex
	commands map[string]Command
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
