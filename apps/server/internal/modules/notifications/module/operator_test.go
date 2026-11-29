package module

import (
	"context"
	"net/http"
	"net/http/httptest"
	"testing"

	"connectrpc.com/connect/v2"

	notificationsv1 "github.com/aedst/server/gen/go/aedst/notifications/v1"
	notificationsv1connect "github.com/aedst/server/gen/go/aedst/notifications/v1/notificationsv1connect"
	notificationsapi "github.com/aedst/server/internal/modules/notifications/api"
	"github.com/aedst/server/internal/platform/config"
	"github.com/aedst/server/internal/platform/modulekit"
	"github.com/aedst/server/internal/platform/operator"
	sharederrors "github.com/aedst/server/internal/shared/errors"
	"github.com/aedst/server/internal/shared/ids"
)

type operatorOwner struct {
	notificationsv1connect.UnimplementedNotificationsOperatorServiceHandler
	authorization string
	got           *notificationsv1.OperatorBroadcastRequest
	err           error
}

func (o *operatorOwner) OperatorBroadcast(ctx context.Context, req *notificationsv1.OperatorBroadcastRequest) (*notificationsv1.OperatorBroadcastResponse, error) {
	info, _ := connect.CallInfoForServerContext(ctx)
	o.authorization, o.got = info.RequestHeader().Get("Authorization"), req
	if o.err != nil {
		return nil, o.err
	}
	return &notificationsv1.OperatorBroadcastResponse{Recipients: 7}, nil
}

func remoteBroadcastCommand(t *testing.T, o *operatorOwner, token operator.TokenSource) operator.Command {
	t.Helper()
	mux := http.NewServeMux()
	mt := modulekit.NewMounter(mux, nil, nil, smallRequestBytes, true)
	modulekit.Mount(mt, notificationsv1connect.RegisterNotificationsOperatorServiceHandler, notificationsv1connect.NotificationsOperatorServiceHandler(o), smallRequestBytes)
	srv := httptest.NewServer(mux)
	t.Cleanup(srv.Close)
	env := modulekit.NewEnv(config.Config{}, nil, nil).For("notifications")
	env.ServiceToken = token
	if err := remote(env, modulekit.RemoteTarget{Name: "notifications", BaseURL: srv.URL, HTTPClient: srv.Client()}); err != nil {
		t.Fatal(err)
	}
	c, ok := env.OperatorCommands().Lookup(notificationsapi.OperatorBroadcast)
	if !ok || c.Unit != "notifications" || c.InTx != nil {
		t.Fatalf("the Remote hook must offer %s without InTx, got %+v (%v)", notificationsapi.OperatorBroadcast, c, ok)
	}
	return c
}

func TestRemoteBroadcast_SendsTheNormalizedMessageUnderTheServiceIdentity(t *testing.T) {
	o, user := &operatorOwner{}, ids.New()
	c := remoteBroadcastCommand(t, o, func(context.Context) (string, error) { return "service-token", nil })
	inv, err := c.Prepare(operator.Args{"title": " T ", "body": "B", "link": "/x", "user_id": user.String()})
	if err != nil {
		t.Fatal(err)
	}
	if inv.Target != (operator.Target{Kind: targetUser, ID: user.String()}) || inv.Args.String("title") != "T" {
		t.Fatalf("Prepare = %+v, want the user target and the trimmed title", inv)
	}
	res, err := c.Apply(context.Background(), "audit-2", inv)
	if err != nil || res["recipients"] != int64(7) {
		t.Fatalf("Apply = %v, %v", res, err)
	}
	b := o.got
	if o.authorization != "Bearer service-token" || b.GetIdempotencyKey() != "audit-2" || b.GetUserId() != user.String() || b.GetTitle() != "T" || b.GetBody() != "B" || b.GetLink() != "/x" {
		t.Errorf("owner saw %+v with %q", b, o.authorization)
	}
}

func TestRemoteBroadcast_ErrorsKeepTheirKind(t *testing.T) {
	o := &operatorOwner{err: connect.NewError(connect.CodeInvalidArgument, "title must not be empty")}
	c := remoteBroadcastCommand(t, o, func(context.Context) (string, error) { return "service-token", nil })
	inv := operator.Invocation{Target: operator.Target{Kind: targetAll}, Args: operator.Args{"title": "x"}}
	if _, err := c.Apply(context.Background(), "k", inv); sharederrors.KindOf(err) != sharederrors.KindValidation {
		t.Fatalf("err = %v, want Validation (so the apply job fails the entry for good)", err)
	}
	noIdentity := remoteBroadcastCommand(t, o, nil)
	if _, err := noIdentity.Apply(context.Background(), "k", inv); sharederrors.KindOf(err) != sharederrors.KindFailedPrecondition {
		t.Fatalf("without a service identity: %v", err)
	}
	if _, err := c.Prepare(operator.Args{"title": "  "}); sharederrors.KindOf(err) != sharederrors.KindValidation {
		t.Fatalf("an empty title must be refused before anything is audited: %v", err)
	}
}
