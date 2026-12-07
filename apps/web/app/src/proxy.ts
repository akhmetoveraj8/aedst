import createMiddleware from "next-intl/middleware";
import { NextRequest, NextResponse } from "next/server";

import { disabledRoutePrefixes } from "@/app/config/modules/registry";
import {
  buildApiContentSecurityPolicy,
  buildContentSecurityPolicy,
  buildReportingEndpoints,
  buildServiceWorkerContentSecurityPolicy,
  buildTrustedTypesReportOnlyPolicy,
  generateNonce,
  parseOrigins,
  sentryCspReportUri,
} from "@/app/config/security/csp";
import {
  classifySession,
  decideRoute,
  type SessionState,
} from "@/app/config/security/route-guard";
import { withoutTrailingSlash } from "@/app/config/trailing-slash";
import { clientEnv, isProduction } from "@/shared/env/client";
import { edgeEnv } from "@/shared/env/edge";
import { legacyLocaleRedirect } from "@/shared/i18n/locales";
import { routing } from "@/shared/i18n/routing";
import { refreshSession } from "@/shared/lib/auth/refresh-session";
import { decodeSessionRoles } from "@/shared/lib/auth/session-claims";
import {
  ACCESS_COOKIE,
  clearSessionCookies,
  isSecureSite,
  REFRESH_COOKIE,
  readSessionCookie,
  type SessionTokens,
  sessionCookieNames,
  sessionCookieParts,
  writeSessionCookies,
} from "@/shared/lib/auth/session-cookies";
import { getServerCapabilities } from "@/shared/lib/capabilities/server";

const handleI18nRouting = createMiddleware(routing);

const mediaOrigins = parseOrigins(edgeEnv.MEDIA_ORIGINS);
const cspReportUri = sentryCspReportUri(clientEnv.NEXT_PUBLIC_SENTRY_DSN);

function withContentSecurityPolicy(policy: string): NextResponse {
  const response = NextResponse.next();
  response.headers.set("content-security-policy", policy);
  return response;
}

/**
 * Per-request pipeline for page routes:
 * 1. mint a CSP nonce (Next stamps it onto its scripts during render);
 * 2. resolve the session — rotating an expired access token via the refresh
 *    cookie *here*, because Server Components cannot set cookies;
 * 3. guard protected pages / skip the login page for signed-in users;
 * 4. delegate locale negotiation to next-intl.
 */
export default async function proxy(request: NextRequest) {
  // Non-document routes: no session, no locale, no nonce - only the (static)
  // CSP, so this file stays the one place a CSP header is emitted.
  const { pathname } = request.nextUrl;
  if (pathname.startsWith("/api/")) {
    return withContentSecurityPolicy(buildApiContentSecurityPolicy());
  }
  if (pathname.startsWith("/serwist/")) {
    return withContentSecurityPolicy(buildServiceWorkerContentSecurityPolicy());
  }

  // One URL per page: `/en/` -> `/en` (308), so canonical links never point
  // at a redirecting form. `skipTrailingSlashRedirect` turned Next's own off.
  const canonicalPath = withoutTrailingSlash(pathname);
  if (canonicalPath) {
    return NextResponse.redirect(
      new URL(`${canonicalPath}${request.nextUrl.search}`, request.url),
      308,
    );
  }

  // Tajik moved from the country code `/tj` to its language tag `/tg`: old
  // bookmarks and indexed links land on the same page (permanent, 308).
  const legacy = legacyLocaleRedirect(`${pathname}${request.nextUrl.search}`);
  if (legacy) {
    return NextResponse.redirect(new URL(legacy, request.url), 308);
  }

  const nonce = generateNonce();
  const csp = buildContentSecurityPolicy({
    nonce,
    isDev: !isProduction,
    upgradeInsecureRequests: isProduction && isSecureSite,
    mediaOrigins,
    reportUri: cspReportUri,
  });

  // A snapshot: the request cookies are rewritten below when a token rotates,
  // and the response must still expire what the browser really holds.
  const held = new Map(
    request.cookies.getAll().map((cookie) => [cookie.name, cookie.value]),
  );
  const readCookie = (name: string) => held.get(name);
  const { session, rotated, ended } = await resolveSession(request, readCookie);

  const accessToken = rotated
    ? rotated.accessToken
    : readSessionCookie(readCookie, ACCESS_COOKIE);
  // Cached per process (TTL), so this is not a network call per request.
  const disabledPrefixes = disabledRoutePrefixes(await getServerCapabilities());
  const decision = decideRoute({
    disabledPrefixes,
    pathname: request.nextUrl.pathname,
    search: request.nextUrl.search,
    session,
    roles:
      session !== "anonymous" && accessToken
        ? decodeSessionRoles(accessToken)
        : [],
  });

  let response: NextResponse;
  if (decision.type === "redirect") {
    response = NextResponse.redirect(new URL(decision.location, request.url));
  } else {
    const requestHeaders = new Headers(request.headers);
    requestHeaders.set("x-nonce", nonce);
    requestHeaders.set("content-security-policy", csp);
    response = handleI18nRouting(
      new NextRequest(request, { headers: requestHeaders }),
    );
  }

  setPolicyHeaders(response, csp);
  if (rotated) {
    writeSessionCookies(response.cookies, rotated, readCookie);
  } else if (ended) {
    clearSessionCookies(response.cookies, readCookie);
  }
  return response;
}

export const config = {
  // `api` and `serwist` take the CSP-only branch at the top of `proxy`;
  // `monitoring` is Sentry's `tunnelRoute` and `ingest` the PostHog reverse
  // proxy (next-intl would 30x-redirect them to add a locale prefix and break
  // them, see next.config.ts); prefetches are skipped so `<Link>` hover does
  // not mint nonces or rotate tokens.
  matcher: [
    // CSP-only branches at the top of `proxy` (no session, no locale).
    "/api/:path*",
    "/serwist/:path*",
    {
      source:
        "/((?!api|trpc|_next|_vercel|monitoring|ingest|serwist|offline|.*\\..*).*)",
      missing: [
        { type: "header", key: "next-router-prefetch" },
        { type: "header", key: "purpose", value: "prefetch" },
      ],
    },
  ],
};

type ResolvedSession = {
  session: SessionState;
  /** Fresh tokens to write back when the access token was rotated. */
  rotated: SessionTokens | null;
  /** The IdP rejected the refresh token: expire the session cookies. */
  ended: boolean;
};

/** Classifies the session and, when the access token expired, rotates it. */
async function resolveSession(
  request: NextRequest,
  readCookie: (name: string) => string | undefined,
): Promise<ResolvedSession> {
  const session = classifySession({
    accessToken: readSessionCookie(readCookie, ACCESS_COOKIE),
    refreshToken: readSessionCookie(readCookie, REFRESH_COOKIE),
  });
  if (session !== "refreshable") {
    return { session, rotated: null, ended: false };
  }
  const refreshToken = readSessionCookie(readCookie, REFRESH_COOKIE) ?? "";
  const result = await refreshSession(refreshToken);
  if (result.status === "ok") {
    // Make the fresh token visible to this same request's Server Components.
    forwardSessionValue(request, ACCESS_COOKIE, result.tokens.accessToken);
    forwardSessionValue(request, REFRESH_COOKIE, result.tokens.refreshToken);
    return { session: "active", rotated: result.tokens, ended: false };
  }
  if (result.status === "rejected") {
    return { session: "anonymous", rotated: null, ended: true };
  }
  if (result.status === "stale") {
    // Probably lost a rotation race to another replica whose cookies are on
    // their way: signed out for this request, cookies left untouched.
    return { session: "anonymous", rotated: null, ended: false };
  }
  // "unavailable": apps/server is down — do not sign the user out for it.
  return { session, rotated: null, ended: false };
}

/** The page CSP plus, when Sentry collects reports, the reporting headers. */
function setPolicyHeaders(response: NextResponse, csp: string): void {
  response.headers.set("content-security-policy", csp);
  if (cspReportUri) {
    response.headers.set(
      "reporting-endpoints",
      buildReportingEndpoints(cspReportUri),
    );
    response.headers.set(
      "content-security-policy-report-only",
      buildTrustedTypesReportOnlyPolicy(cspReportUri),
    );
  }
}

/**
 * Makes a rotated token visible to this same request's Server Components, in
 * the same shape the response cookies will have (whole or chunked).
 */
function forwardSessionValue(
  request: NextRequest,
  name: string,
  value: string,
): void {
  for (const stale of sessionCookieNames(name)) {
    request.cookies.delete(stale);
  }
  for (const part of sessionCookieParts(name, value) ?? []) {
    request.cookies.set(part.name, part.value);
  }
}
