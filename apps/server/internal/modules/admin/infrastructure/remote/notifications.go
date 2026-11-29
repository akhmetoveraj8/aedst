package remote

import (
	"context"

	notificationsv1 "github.com/aedst/server/gen/go/aedst/notifications/v1"
	notificationsv1connect "github.com/aedst/server/gen/go/aedst/notifications/v1/notificationsv1connect"
	"github.com/aedst/server/internal/platform/modulekit"
)

// Notifications is the read side of the notifications module reached over
// NotificationsOperatorService.
type Notifications struct {
	client notificationsv1connect.NotificationsOperatorServiceClient
}

// NewNotifications builds the client of the notifications module at target.
func NewNotifications(target modulekit.RemoteTarget) *Notifications {
	return &Notifications{client: notificationsv1connect.NewNotificationsOperatorServiceClient(modulekit.NewClient(target))}
}

func (n *Notifications) CountActiveDevices(ctx context.Context) (int64, error) {
	res, err := n.client.CountAllActiveDevices(ctx, &notificationsv1.CountAllActiveDevicesRequest{})
	if err != nil {
		return 0, modulekit.ErrorFromConnect("admin.remote.CountActiveDevices", err)
	}
	return res.GetDevices(), nil
}
