import { TransportProvider } from "@connectrpc/connect-query";
import type { Decorator } from "@storybook/nextjs-vite";
import { QueryClientProvider } from "@tanstack/react-query";
import { NextIntlClientProvider } from "next-intl";
import { NuqsTestingAdapter } from "nuqs/adapters/testing";
import { type ReactNode, useState } from "react";

import { AuthProvider } from "@/shared/lib/auth/auth-provider";
import { makeQueryClient } from "@/shared/lib/query-client";
import { backend, type MockRpc } from "@/test/mocks/transport";
import authMessages from "@i18n/auth/en.json";
import commonMessages from "@i18n/common/en.json";
import mediaMessages from "@i18n/media/en.json";
import notificationsMessages from "@i18n/notifications/en.json";
import searchMessages from "@i18n/search/en.json";
import tasksMessages from "@i18n/tasks/en.json";

const messages = {
  common: commonMessages,
  auth: authMessages,
  tasks: tasksMessages,
  search: searchMessages,
  notifications: notificationsMessages,
  media: mediaMessages,
};

/**
 * Story parameters read below: `rpc` (MockRpc[]: what the backend answers),
 * `searchParams` (initial nuqs URL string, e.g. `?q=docs`), `roles` (default a plain user).
 */

/**
 * Wraps a composite module screen in the same provider stack the app builds
 * (i18n, Connect transport, TanStack Query, URL state, auth), backed by the
 * in-memory typed transport of the component tests (`src/test/mocks/transport.ts`)
 * - no network, no service worker. A story declares what the backend answers
 * with `parameters.rpc`; a call it does not declare fails with `unimplemented`.
 */
export const withAppProviders: Decorator = (Story, context) => (
  <AppProviders
    rpc={readRpc(context.parameters["rpc"])}
    searchParams={readSearchParams(context.parameters["searchParams"])}
    roles={readRoles(context.parameters["roles"])}
  >
    <Story />
  </AppProviders>
);

// Storybook types parameters as `any`: narrow each one at this boundary.
const isMockRpcList = (value: unknown): value is MockRpc[] =>
  Array.isArray(value) &&
  value.every((item: unknown) => typeof item === "function");

const readRpc = (value: unknown): readonly MockRpc[] =>
  isMockRpcList(value) ? value : [];

const readSearchParams = (value: unknown): string =>
  typeof value === "string" ? value : "";

const isStringList = (value: unknown): value is string[] =>
  Array.isArray(value) &&
  value.every((item: unknown) => typeof item === "string");

const readRoles = (value: unknown): readonly string[] =>
  isStringList(value) ? value : ["user"];

function AppProviders({
  rpc,
  searchParams,
  roles,
  children,
}: {
  rpc: readonly MockRpc[];
  searchParams: string;
  roles: readonly string[];
  children: ReactNode;
}) {
  // A lazy initializer keeps one client per mounted story (TanStack Query's
  // documented pattern); it is never replaced, so there is no setter.
  const [queryClient] = useState(() => {
    backend.reset();
    backend.use(...rpc);
    const client = makeQueryClient();
    client.setDefaultOptions({
      queries: { retry: false, staleTime: Number.POSITIVE_INFINITY },
      mutations: { retry: false },
    });
    return client;
  });

  return (
    <NextIntlClientProvider locale="en" messages={messages}>
      <TransportProvider transport={backend.transport}>
        <QueryClientProvider client={queryClient}>
          <NuqsTestingAdapter hasMemory searchParams={searchParams}>
            <AuthProvider initialUserId="story-user" initialRoles={roles}>
              {children}
            </AuthProvider>
          </NuqsTestingAdapter>
        </QueryClientProvider>
      </TransportProvider>
    </NextIntlClientProvider>
  );
}
