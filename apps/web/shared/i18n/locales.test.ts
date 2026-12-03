import { describe, expect, it } from "vitest";

import { legacyLocaleRedirect, locales } from "@/shared/i18n/locales";

describe("locales", () => {
  it("uses the shared catalogue codes, which are BCP 47 tags (Tajik is tg)", () => {
    expect(locales).toEqual(["en", "ru", "tg", "uz", "ar"]);
  });

  it.each([
    ["/tj", "/tg"],
    ["/tj/tasks/42?tab=files#top", "/tg/tasks/42?tab=files#top"],
    ["/tj?next=%2Ftasks", "/tg?next=%2Ftasks"],
  ])("redirects the retired prefix %s to %s", (from, to) => {
    expect(legacyLocaleRedirect(from)).toBe(to);
  });

  it.each(["/tg/tasks", "/en", "/tjx", "/", "/api/tj"])(
    "does not touch %s",
    (path) => {
      expect(legacyLocaleRedirect(path)).toBeNull();
    },
  );
});
