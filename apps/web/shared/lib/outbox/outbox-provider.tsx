"use client";

import { useQueryClient } from "@tanstack/react-query";
import { createContext, use, useEffect, useRef, useState } from "react";

import { useAuth } from "@/shared/lib/auth/auth-provider";
import { registerBeforeSignOut } from "@/shared/lib/auth/sign-out-hooks";
import { reportError } from "@/shared/lib/errors/report-error";
import { startDelivery } from "@/shared/lib/outbox/delivery";
import { createIdbOutboxStore } from "@/shared/lib/outbox/idb-store";
import { createOutbox, type Outbox } from "@/shared/lib/outbox/outbox";
import type { OutboxHandler, OutboxRecord } from "@/shared/lib/outbox/types";

/** `null` while signed out or before the browser store is open. */
export const OutboxContext = createContext<Outbox | null>(null);

export function useOutbox(): Outbox | null {
  return use(OutboxContext);
}

/**
 * The queue's records (pending and parked), refreshed on every change. Empty
 * until the store has been read.
 */
export function useOutboxItems(): readonly OutboxRecord[] {
  const outbox = useOutbox();
  // Tagged with the outbox they were read from, so another user's (or no)
  // outbox never shows the previous one's records.
  const [read, setRead] = useState<{
    outbox: Outbox;
    items: readonly OutboxRecord[];
  } | null>(null);

  useEffect(() => {
    if (!outbox) {
      return undefined;
    }
    let active = true;
    const refresh = async () => {
      try {
        const items = await outbox.list();
        if (active) {
          setRead({ outbox, items });
        }
      } catch (error) {
        reportError(error, { source: "query", feature: "outbox" });
      }
    };
    void refresh();
    const off = outbox.subscribe(() => void refresh());
    return () => {
      active = false;
      off();
    };
  }, [outbox]);

  return read?.outbox === outbox ? read.items : NO_ITEMS;
}

const NO_ITEMS: readonly OutboxRecord[] = [];

function indexHandlers(
  list: readonly OutboxHandler[],
): ReadonlyMap<string, OutboxHandler> {
  return new Map(list.map((handler) => [handler.type, handler]));
}

/**
 * Owns the signed-in user's outbox: opens the IndexedDB store, wires the
 * handlers feature modules contribute, starts delivery (enqueue / online /
 * visibility), refetches server data after a delivery and drops the queue
 * when the user signs out - before the cookies go (sign-out hook) or because
 * the session expired (user id turned null).
 */
export function OutboxProvider({
  loadHandlers,
  children,
}: {
  loadHandlers: () => Promise<readonly OutboxHandler[]>;
  children: React.ReactNode;
}) {
  const { userId } = useAuth();
  const queryClient = useQueryClient();
  // Tagged with its owner: after sign-out (or a user switch) the old outbox
  // is gone from context in the same render, before the effect runs.
  const [session, setSession] = useState<{
    owner: string;
    outbox: Outbox;
  } | null>(null);
  const outbox = session?.owner === userId ? session.outbox : null;
  const hadUser = useRef(false);

  useEffect(() => {
    if (!userId) {
      if (hadUser.current) {
        hadUser.current = false;
        void createIdbOutboxStore()
          .clear()
          .catch((error: unknown) =>
            reportError(error, { source: "mutation", feature: "outbox" }),
          );
      }
      return undefined;
    }
    hadUser.current = true;
    let handlers: Promise<ReadonlyMap<string, OutboxHandler>> | undefined;
    const created = createOutbox({
      store: createIdbOutboxStore(),
      owner: userId,
      handlers: () => {
        handlers ??= loadHandlers().then(indexHandlers);
        return handlers;
      },
    });
    // oxlint-disable-next-line react/set-state-in-effect -- creating the outbox opens IndexedDB and clears other accounts' items, so it cannot happen during render (or SSR); the effect publishes it to context
    setSession({ owner: userId, outbox: created });
    const stopDelivery = startDelivery(created);
    const offSignOut = registerBeforeSignOut(() => created.clear());
    const offEvents = created.subscribe((event) => {
      // Once per drain, not per delivered item: the one place that
      // refetches everything (a delivered write may touch any module).
      if (event.kind === "drained") {
        void queryClient.invalidateQueries();
      }
    });
    return () => {
      stopDelivery();
      offSignOut();
      offEvents();
    };
  }, [userId, queryClient, loadHandlers]);

  return <OutboxContext value={outbox}>{children}</OutboxContext>;
}
