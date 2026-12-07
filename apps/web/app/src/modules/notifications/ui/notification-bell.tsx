"use client";

import { useQuery } from "@connectrpc/connect-query";
import { Notification03Icon } from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useTranslations } from "next-intl";
import { useEffect } from "react";

import { useMarkNotifications } from "@/modules/notifications/lib/use-notifications";
import { usePushKeyRotation } from "@/modules/notifications/lib/use-push-key-rotation";
import { usePushSignOutCleanup } from "@/modules/notifications/lib/use-push-sign-out-cleanup";
import { NotificationsService } from "@/shared/api/connect/client";
import { Link } from "@/shared/i18n/navigation";
import { track } from "@/shared/lib/analytics/analytics";
import { reportError } from "@/shared/lib/errors/report-error";
import { useOnlineStatus } from "@/shared/lib/hooks/use-online-status";
import { setAppBadge } from "@/shared/lib/pwa/app-badge";
import { isRecord } from "@/shared/lib/utils/is-record";

const POLL_MS = 60_000;

/** A string field of a service worker message (sw.ts posts only strings). */
function textField(value: unknown, fallback: string): string {
  return typeof value === "string" ? value : fallback;
}

/**
 * Header bell with the unread count. Polls while the tab is visible and
 * online (TanStack Query pauses `refetchInterval` in background tabs), and
 * refreshes immediately when the service worker reports a push was clicked.
 */
export function NotificationBell() {
  const t = useTranslations("notifications.bell");
  const online = useOnlineStatus();
  const { invalidate } = useMarkNotifications();
  usePushSignOutCleanup();
  usePushKeyRotation();
  const { data } = useQuery(
    NotificationsService.method.getUnreadCount,
    {},
    {
      refetchInterval: online ? POLL_MS : false,
      refetchOnWindowFocus: true,
      meta: { feature: "notifications" },
    },
  );
  const unread = data?.unread ?? 0;

  // Installed PWA: mirror the unread count on the app icon (cleared at sign-out).
  useEffect(() => {
    void setAppBadge(unread);
  }, [unread]);

  useEffect(() => {
    // Typed as always present, but absent outside secure contexts.
    if (!("serviceWorker" in navigator)) {
      return undefined;
    }
    const container = navigator.serviceWorker;
    const onMessage = (event: MessageEvent<unknown>) => {
      const message = event.data;
      if (!isRecord(message)) {
        return;
      }
      if (message["type"] === "SW_ERROR") {
        reportError(
          new Error(textField(message["message"], "service worker error")),
          {
            source: "service-worker",
            feature: textField(message["feature"], "notifications"),
          },
        );
        return;
      }
      if (message["type"] === "NOTIFICATION_CLICKED") {
        track("notification_opened", {
          kind: textField(message["kind"], "unknown"),
          via: "push",
        });
        void invalidate();
      }
    };
    container.addEventListener("message", onMessage);
    return () => container.removeEventListener("message", onMessage);
  }, [invalidate]);

  const label =
    unread > 0 ? t("labelWithCount", { count: unread }) : t("label");

  return (
    <Link
      href="/notifications"
      aria-label={label}
      title={label}
      className="relative inline-flex size-9 items-center justify-center rounded-md hover:bg-muted"
    >
      <HugeiconsIcon
        icon={Notification03Icon}
        strokeWidth={2}
        className="size-5"
      />
      {unread > 0 && (
        <span
          aria-hidden="true"
          className="absolute -inset-e-0.5 -top-0.5 min-w-5 rounded-full bg-destructive px-1 text-center text-[11px]/5 font-semibold text-white"
        >
          {unread > 99 ? "99+" : unread}
        </span>
      )}
    </Link>
  );
}
