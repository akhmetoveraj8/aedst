import { expect, type Page } from "@playwright/test";

/**
 * Playwright helpers for the in-memory stand-in of apps/server
 * (`../mock-api/server.mjs`, port 8181), used by the e2e suites of `app` and
 * `admin`. Each project keeps its own fixtures (sign-in path, consent cookie)
 * and imports only these contract-level helpers.
 */
export const MOCK_API_URL = "http://127.0.0.1:8181";

export type SeededUser = { email: string; password: string; userId: string };

async function mockPost<T>(path: string, body: object): Promise<T> {
  const response = await fetch(`${MOCK_API_URL}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    throw new Error(`mock API ${path} -> ${response.status}`);
  }
  return (await response.json()) as T;
}

export const mockApi = {
  seedUser: (
    email: string,
    tasks = 25,
    options: { roles?: string[]; notifications?: number } = {},
  ) => mockPost<SeededUser>("/__test/seed", { email, tasks, ...options }),
  /** The access token stops working; the refresh token still does. */
  expireAccessToken: (email: string) =>
    mockPost("/__test/expire-access", { email }),
  /** The whole session is revoked server-side. */
  revokeSession: (email: string) =>
    mockPost("/__test/revoke-session", { email }),
};

/** Fills and submits the mock identity provider's own login form. */
export async function submitIdpForm(
  page: Page,
  email: string,
  password: string,
  button: "Continue" | "Register",
) {
  await expect(page).toHaveURL(/127\.0\.0\.1:8181\/oidc\/authorize/);
  await page.getByLabel("IdP email").fill(email);
  await page.getByLabel("IdP password").fill(password);
  await page.getByRole("button", { name: button }).click();
}
