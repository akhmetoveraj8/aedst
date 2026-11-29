// Package api is the notifications module's public boundary. Nothing outside
// this module may import notifications' other packages. Notifications are
// created from other modules' integration events (infrastructure/events);
// the one synchronous write entry point is Broadcaster, used by the admin
// module inside its audit transaction.
package api

import (
	"context"

	"github.com/jackc/pgx/v5"

	"github.com/aedst/server/internal/modules/notifications/application"
	"github.com/aedst/server/internal/modules/notifications/domain"
	"github.com/aedst/server/internal/shared/ids"
)

type (
	Notification = domain.Notification
	Kind         = domain.Kind
	Platform     = domain.Platform
	Preferences  = domain.Preferences
	Broadcast    = domain.Broadcast
	ListResult   = application.ListResult
)

const (
	KindTaskCompleted = domain.KindTaskCompleted
	KindTaskDueSoon   = domain.KindTaskDueSoon
	KindMediaReady    = domain.KindMediaReady
	KindSystem        = domain.KindSystem

	PlatformWebPush = domain.PlatformWebPush
	PlatformFCM     = domain.PlatformFCM
	PlatformAPNs    = domain.PlatformAPNs
)

// Service is everything a transport can do with notifications. Every method
// takes userID explicitly, derived by the caller from the authenticated
// context.
type Service interface {
	ListNotifications(ctx context.Context, userID ids.ID, unreadOnly bool, limit int32, token string) (ListResult, error)
	GetUnreadCount(ctx context.Context, userID ids.ID) (int, error)
	MarkRead(ctx context.Context, userID ids.ID, notificationIDs ...ids.ID) error
	MarkAllRead(ctx context.Context, userID ids.ID) (int, error)
	RegisterPushDevice(ctx context.Context, userID ids.ID, platform Platform, token, endpoint, p256dh, auth, apnsTopic string, apnsSandbox bool, name, locale string) (ids.ID, error)
	UnregisterPushDevice(ctx context.Context, userID, deviceID ids.ID) error
	WebPushPublicKey() string
	GetPreferences(ctx context.Context, userID ids.ID) (Preferences, error)
	UpdatePreferences(ctx context.Context, userID ids.ID, p Preferences) (Preferences, error)
}

// OperatorBroadcast is the operator command (internal/platform/operator) that
// sends a SYSTEM notification. Args: "title", "body", "link" and optionally
// "user_id" (absent = every known user). Audited as this action name: never
// rename it.
const OperatorBroadcast = "notification.broadcast"

// Broadcaster is the in-process operator surface. BroadcastTx runs in the audit
// entry's transaction and is called only by notifications' own operator command
// (module/operator.go): no other module calls a *Tx method of this api.
// userID nil means every known user.
type Broadcaster interface {
	BroadcastTx(ctx context.Context, tx pgx.Tx, userID *ids.ID, b Broadcast) (recipients int64, err error)
	CountActiveDevices(ctx context.Context) (int64, error)
}

// Operator is the network-safe part of the operator surface: plain values, no
// transaction, safe to repeat. The admin module uses it (through the
// NotificationsOperatorService RPCs) when notifications is not hosted in its
// process; it replaces Broadcaster.BroadcastTx across a process boundary.
type Operator interface {
	// BroadcastIdempotent sends a SYSTEM notification (userID nil = every known
	// user) and returns the recipient count. A repeated call with the same key and
	// message returns the first count and sends nothing more.
	BroadcastIdempotent(ctx context.Context, idempotencyKey string, userID *ids.ID, b Broadcast) (recipients int64, err error)
	CountActiveDevices(ctx context.Context) (int64, error)
}

var (
	_ Service     = (*application.Service)(nil)
	_ Broadcaster = (*application.Service)(nil)
	_ Operator    = (*application.Service)(nil)
)
