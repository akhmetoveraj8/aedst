"use client";

import { useCallback, useEffect, useState, useSyncExternalStore } from "react";

/** Chromium's install event (not in lib.dom). */
type BeforeInstallPromptEvent = Event & {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
};

export type InstallState =
  /** Already running as an installed app, or nothing to offer. */
  | { kind: "unavailable" }
  /** Chromium: we hold a deferred `beforeinstallprompt` and can prompt. */
  | { kind: "promptable"; install: () => Promise<"accepted" | "dismissed"> }
  /** iOS/iPadOS Safari: no prompt API — show "Share → Add to Home Screen". */
  | { kind: "ios" };

function isStandalone(): boolean {
  return (
    window.matchMedia("(display-mode: standalone)").matches ||
    (navigator as Navigator & { standalone?: boolean }).standalone === true
  );
}

function isIosSafari(): boolean {
  const ua = navigator.userAgent;
  const iOS =
    /iPad|iPhone|iPod/.test(ua) ||
    // iPadOS 13+ reports itself as a Mac with touch.
    (ua.includes("Macintosh") && navigator.maxTouchPoints > 1);
  return iOS && ua.includes("Safari") && !/CriOS|FxiOS|EdgiOS/.test(ua);
}

type Platform = "standalone" | "ios" | "other";

function detectPlatform(): Platform {
  if (isStandalone()) {
    return "standalone";
  }
  return isIosSafari() ? "ios" : "other";
}

/** The server and the hydration render cannot know the platform. */
const serverPlatform = (): Platform => "other";
/** Display mode and user agent do not change while the page is open. */
const subscribeToNothing = () => () => {};

function isInstallPromptEvent(event: Event): event is BeforeInstallPromptEvent {
  return "prompt" in event && typeof event.prompt === "function";
}

/**
 * Install UX across engines: Chromium fires `beforeinstallprompt` (kept and
 * replayed from a button), iOS Safari has no API and gets instructions,
 * Firefox/desktop Safari use their own browser UI (nothing to show).
 */
export function useInstallPrompt(): InstallState {
  const [deferred, setDeferred] = useState<BeforeInstallPromptEvent | null>(
    null,
  );
  const detected = useSyncExternalStore(
    subscribeToNothing,
    detectPlatform,
    serverPlatform,
  );
  const [installed, setInstalled] = useState(false);
  const platform: Platform = installed ? "standalone" : detected;

  useEffect(() => {
    const onPrompt = (event: Event) => {
      event.preventDefault();
      if (isInstallPromptEvent(event)) {
        setDeferred(event);
      }
    };
    const onInstalled = () => {
      setDeferred(null);
      setInstalled(true);
    };
    window.addEventListener("beforeinstallprompt", onPrompt);
    window.addEventListener("appinstalled", onInstalled);
    return () => {
      window.removeEventListener("beforeinstallprompt", onPrompt);
      window.removeEventListener("appinstalled", onInstalled);
    };
  }, []);

  const install = useCallback(async () => {
    if (!deferred) {
      return "dismissed" as const;
    }
    await deferred.prompt();
    const { outcome } = await deferred.userChoice;
    setDeferred(null);
    return outcome;
  }, [deferred]);

  if (platform === "standalone") {
    return { kind: "unavailable" };
  }
  if (deferred) {
    return { kind: "promptable", install };
  }
  return platform === "ios" ? { kind: "ios" } : { kind: "unavailable" };
}
