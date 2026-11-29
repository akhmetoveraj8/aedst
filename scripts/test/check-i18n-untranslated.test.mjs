// Negative self-test of scripts/check-i18n-untranslated.mjs. Run: `node --test scripts/test`.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { findUntranslated, flatten, isLanguageNeutral } from "../check-i18n-untranslated.mjs";

test("flatten turns nested messages into dotted keys", () => {
  assert.deepEqual(flatten({ a: { b: "x" }, c: "y" }), { "a.b": "x", c: "y" });
});

test("language-neutral strings are not reported", () => {
  for (const s of ["{count}", "$0", "AEDST", "OK", "JSON", "iOS", "12:30", "{n, plural, one {#} other {#}}"]) {
    assert.equal(isLanguageNeutral(s), true, s);
  }
  for (const s of ["Save", "New task", "Delete this task?", "Media"]) {
    assert.equal(isLanguageNeutral(s), false, s);
  }
});

test("an English value copied into another locale is found", () => {
  const root = mkdtempSync(path.join(tmpdir(), "i18n-"));
  mkdirSync(path.join(root, "tasks"));
  writeFileSync(path.join(root, "tasks", "en.json"), JSON.stringify({ list: { save: "Save", count: "{n}" } }));
  writeFileSync(path.join(root, "tasks", "ru.json"), JSON.stringify({ list: { save: "Save", count: "{n}" } }));
  writeFileSync(path.join(root, "tasks", "uz.json"), JSON.stringify({ list: { save: "Saqlash", count: "{n}" } }));
  assert.deepEqual(findUntranslated(root), ["tasks/ru:list.save"]);
});
