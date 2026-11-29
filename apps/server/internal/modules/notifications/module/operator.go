package module

import (
	"context"

	"github.com/jackc/pgx/v5"

	notificationsv1 "github.com/aedst/server/gen/go/aedst/notifications/v1"
	notificationsv1connect "github.com/aedst/server/gen/go/aedst/notifications/v1/notificationsv1connect"
	notificationsapi "github.com/aedst/server/internal/modules/notifications/api"
	"github.com/aedst/server/internal/platform/modulekit"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
)

// The operator mutations notifications offers to the auditor
// (internal/platform/operator): admin audits them, notifications performs them.

// Audit target kinds of a broadcast.
const (
	targetUser = "user"
	targetAll  = "all_users"
)

// broadcastCommand is "notification.broadcast". inTx (same database) and apply
// (idempotent on the audit entry id) send a SYSTEM notification to one user (nil
// = every known user) and return the recipient count.
func broadcastCommand(
	inTx func(ctx context.Context, tx pgx.Tx, userID *ids.ID, b notificationsapi.Broadcast) (int64, error),
	apply func(ctx context.Context, key string, userID *ids.ID, b notificationsapi.Broadcast) (int64, error),
	available func() error,
) operator.Command {
	result := func(n int64, err error) (operator.Result, error) {
		if err != nil {
			return nil, err
		}
		return operator.Result{"recipients": n}, nil
	}
	c := operator.Command{
		Action: notificationsapi.OperatorBroadcast,
		// The applied audit entry keeps the title and the recipient count, as before
		// the operator-command contract; the text itself is the notification's.
		AuditOmit: []string{"body", "link"},
		// Validate now so a message the owner would refuse is never audited or queued.
		// Validate normalizes in place; the normalized text is stored and later sent.
		Prepare: func(args operator.Args) (operator.Invocation, error) {
			b := notificationsapi.Broadcast{Title: args.String("title"), Body: args.String("body"), Link: args.String("link")}
			if err := b.Validate(); err != nil {
				return operator.Invocation{}, err
			}
			target := operator.Target{Kind: targetAll}
			if raw := args.String("user_id"); raw != "" {
				id, err := ids.Parse(raw)
				if err != nil {
					return operator.Invocation{}, sharederrors.Validation("notifications.operator", "user_id must be a UUID")
				}
				target = operator.Target{Kind: targetUser, ID: id.String()}
			}
			return operator.Invocation{Target: target, Args: operator.Args{"title": b.Title, "body": b.Body, "link": b.Link}}, nil
		},
		Apply: func(ctx context.Context, key string, inv operator.Invocation) (operator.Result, error) {
			user, b, err := decodeBroadcast(inv)
			if err != nil {
				return nil, err
			}
			return result(apply(ctx, key, user, b))
		},
		Available: available,
	}
	if inTx != nil {
		c.InTx = func(ctx context.Context, tx pgx.Tx, inv operator.Invocation) (operator.Result, error) {
			user, b, err := decodeBroadcast(inv)
			if err != nil {
				return nil, err
			}
			return result(inTx(ctx, tx, user, b))
		}
	}
	return c
}

// decodeBroadcast reads an invocation back, also one stored in a pending audit
// entry before a restart.
func decodeBroadcast(inv operator.Invocation) (*ids.ID, notificationsapi.Broadcast, error) {
	b := notificationsapi.Broadcast{Title: inv.Args.String("title"), Body: inv.Args.String("body"), Link: inv.Args.String("link")}
	if inv.Target.Kind != targetUser {
		return nil, b, nil
	}
	id, err := ids.Parse(inv.Target.ID)
	if err != nil {
		return nil, b, sharederrors.Validation("notifications.operator", "the invocation has an invalid user id")
	}
	return &id, b, nil
}

// remoteOperator applies notifications' operator commands over
// NotificationsOperatorService under the process's service identity.
type remoteOperator struct {
	client notificationsv1connect.NotificationsOperatorServiceClient
	token  operator.TokenSource
}

func (r remoteOperator) available() error {
	if r.token == nil {
		return operator.ErrNoServiceIdentity()
	}
	return nil
}

func (r remoteOperator) broadcast(ctx context.Context, key string, userID *ids.ID, b notificationsapi.Broadcast) (int64, error) {
	ctx, err := operator.AsService(ctx, r.token)
	if err != nil {
		return 0, err
	}
	req := &notificationsv1.OperatorBroadcastRequest{Title: b.Title, Body: b.Body, Link: b.Link, IdempotencyKey: key}
	if userID != nil {
		req.UserId = userID.String()
	}
	res, err := r.client.OperatorBroadcast(ctx, req)
	if err != nil {
		return 0, modulekit.ErrorFromConnect("notifications.remote.OperatorBroadcast", err)
	}
	return res.GetRecipients(), nil
}

// remote offers notifications' operator commands for a process that does not
// host notifications (AEDST_MODULE_NOTIFICATIONS_URL); the reads admin needs are
// admin's own network client.
func remote(env *modulekit.Env, target modulekit.RemoteTarget) error {
	ops := remoteOperator{client: notificationsv1connect.NewNotificationsOperatorServiceClient(modulekit.NewClient(target)), token: env.ServiceToken}
	env.OfferOperatorCommand(broadcastCommand(nil, ops.broadcast, ops.available))
	return nil
}
