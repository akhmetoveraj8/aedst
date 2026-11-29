package application

import (
	"context"
	"maps"

	"github.com/jackc/pgx/v5"

	"github.com/aedst/server/internal/modules/admin/domain"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
)

// execute runs one of admin's own RPCs as the operator command it is.
func (s *Service) execute(ctx context.Context, actor domain.Actor, action string, args operator.Args, reason string) (operator.Result, error) {
	c, ok := s.d.Commands.Lookup(action)
	if !ok {
		return nil, errNotConfigured(action)
	}
	inv, err := c.Prepare(args)
	if err != nil {
		return nil, err
	}
	return s.Run(ctx, operator.Actor(actor), c, inv, reason)
}

// Run audits and performs one invocation (operator.Auditor). When the owner
// shares admin's database the effect and the audit entry commit in ONE
// transaction, so there is never an effect without an entry or an entry without
// the effect; otherwise it takes the audit-first path.
func (s *Service) Run(ctx context.Context, actor operator.Actor, c operator.Command, inv operator.Invocation, reason string) (operator.Result, error) {
	if reason != "" || c.ReasonRequired {
		var err error
		if reason, err = domain.NormalizeReason(reason); err != nil {
			return nil, err
		}
	}
	entry := domain.AuditEntry{
		ID: ids.New(), Actor: domain.Actor(actor), Action: c.Action,
		TargetKind: inv.Target.Kind, TargetID: inv.Target.ID, Reason: reason, CreatedAt: s.d.Clock.Now(),
	}
	if c.InTx == nil || s.d.SameDatabase == nil || !s.d.SameDatabase(c.Unit) {
		return nil, s.auditFirst(ctx, c, inv, entry)
	}
	var result operator.Result
	err := s.d.Tx.Run(ctx, func(ctx context.Context, tx pgx.Tx) error {
		r, err := c.InTx(ctx, tx, inv)
		if err != nil {
			return err
		}
		result = r
		entry.Metadata = merged(inv.Args, r, c.AuditOmit)
		return s.d.Audit.InsertTx(ctx, tx, entry)
	})
	if err != nil {
		return nil, err
	}
	return result, nil
}

// merged is the audit metadata of an applied invocation: its arguments except
// the ones the command keeps out of the audit, and what the effect reported.
func merged(args operator.Args, result operator.Result, omit []string) map[string]any {
	out := make(map[string]any, len(args)+len(result))
	maps.Copy(out, args)
	for _, k := range omit {
		delete(out, k)
	}
	maps.Copy(out, result)
	return out
}

func errNotConfigured(action string) error {
	return sharederrors.FailedPrecondition("admin.operator", "no module offers the operator command "+action+" in this process")
}
