package application

import (
	"context"

	"github.com/jackc/pgx/v5"

	"github.com/aedst/server/internal/modules/admin/domain"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
)

// The audit-first path (docs/content/decisions/0020-location-transparent-units.md).
//
// When the module that owns the target does not share admin's database (it runs on
// its own, or in another process), no transaction can hold both the audit entry and
// the effect. Admin writes the entry first, in state pending, and the admin.apply
// job in the SAME transaction; the job performs the effect through the command's
// Apply (idempotent on the audit entry id) and resolves the entry. So there is never
// an effect without an entry, and an entry that stays pending or turns failed says
// honestly that the effect did not happen.

// ApplyQueue enqueues the admin.apply job for an audit entry inside tx.
type ApplyQueue interface {
	EnqueueApplyTx(ctx context.Context, tx pgx.Tx, auditID ids.ID) error
}

// auditFirst writes the pending entry and its job. A command that cannot be
// applied at all (Available fails: a remote owner without a service identity) is
// refused before anything is written.
func (s *Service) auditFirst(ctx context.Context, c operator.Command, inv operator.Invocation, entry domain.AuditEntry) error {
	if c.Available != nil {
		if err := c.Available(); err != nil {
			return err
		}
	}
	if s.d.Queue == nil {
		return sharederrors.FailedPrecondition("admin.operator", "the audit-first path has no job queue in this process")
	}
	entry.Metadata = map[string]any(inv.Args)
	if entry.Metadata == nil {
		entry.Metadata = map[string]any{}
	}
	return s.d.Tx.Run(ctx, func(ctx context.Context, tx pgx.Tx) error {
		if err := s.d.Audit.InsertPendingTx(ctx, tx, entry); err != nil {
			return err
		}
		return s.d.Queue.EnqueueApplyTx(ctx, tx, entry.ID)
	})
}
