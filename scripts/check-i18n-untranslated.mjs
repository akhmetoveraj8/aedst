#!/usr/bin/env node
// Finds strings that are still English in a non-English locale of the shared catalogs
// (packages/i18n/<module>/<locale>.json, the one source every platform builds from).
//
//   node scripts/check-i18n-untranslated.mjs                 report and fail on any new untranslated string
//   node scripts/check-i18n-untranslated.mjs --write-baseline accept today's list (scripts/i18n-untranslated.baseline)
//
// The parity gate (check-i18n-parity.mjs) proves every key exists in every locale; it cannot see that
// `new-feature-web.mjs` (and agents) fill all five locales with the English text. This gate does: a value
// equal to the English one in ru/tg/uz/ar is untranslated, unless it is a word that is the same in every
// language (a brand, a unit, a placeholder-only string) or it is listed in the baseline. The baseline is a
// ratchet: existing debt is visible and counted, a new identical string fails.
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const CATALOGS = path.join(ROOT, "packages", "i18n");
const BASELINE = path.join(ROOT, "scripts", "i18n-untranslated.baseline");
const LOCALES = ["ru", "tg", "uz", "ar"];

/** Flattens nested messages to "a.b.c" -> string. */
export function flatten(obj, prefix = "", out = {}) {
  for (const [k, v] of Object.entries(obj ?? {})) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object") flatten(v, key, out);
    else if (typeof v === "string") out[key] = v;
  }
  return out;
}

/** True when a string legitimately reads the same in every language. */
export function isLanguageNeutral(text) {
  // ICU placeholders and plural/select blocks nest ({n, plural, one {#} other {#}}): strip innermost first.
  let icu = text;
  for (let prev = ""; prev !== icu; ) {
    prev = icu;
    icu = icu.replace(/\{[^{}]*\}/g, "");
  }
  const stripped = icu
    .replace(/<\/?[a-z][^>]*>/gi, "") // rich-text tags
    .replace(/https?:\/\/\S+/g, "")
    .replace(/[\d\s.,:;!?%/()+\-–—…·•#@&*'"«»“”|$€£¥₽]+/g, "");
  if (stripped.length === 0) return true; // placeholders, numbers and punctuation only
  // A single token without spaces that looks like a brand, code or unit: AEDST, OK, JSON, PDF, MB, iOS.
  return /^[A-Za-z][A-Za-z0-9]{0,11}$/.test(stripped) && (/^[A-Z0-9]+$/.test(stripped) || /^[a-z]+[A-Z]/.test(stripped));
}

export function findUntranslated(root = CATALOGS) {
  const out = [];
  for (const module of readdirSync(root).sort()) {
    const dir = path.join(root, module);
    if (!statSync(dir).isDirectory() || !existsSync(path.join(dir, "en.json"))) continue;
    const en = flatten(JSON.parse(readFileSync(path.join(dir, "en.json"), "utf8")));
    for (const locale of LOCALES) {
      const file = path.join(dir, `${locale}.json`);
      if (!existsSync(file)) continue; // parity gate reports a missing file
      const other = flatten(JSON.parse(readFileSync(file, "utf8")));
      for (const [key, text] of Object.entries(en)) {
        if (other[key] === text && !isLanguageNeutral(text)) out.push(`${module}/${locale}:${key}`);
      }
    }
  }
  return out;
}

function main(argv) {
  const found = findUntranslated();
  if (argv.includes("--write-baseline")) {
    writeFileSync(BASELINE, `# Strings still identical to English (scripts/check-i18n-untranslated.mjs). A ratchet: translate and delete lines; never add.\n${found.join("\n")}\n`);
    console.log(`wrote ${found.length} entries to scripts/i18n-untranslated.baseline`);
    return 0;
  }
  const baseline = new Set(
    existsSync(BASELINE)
      ? readFileSync(BASELINE, "utf8")
          .split("\n")
          .map((l) => l.trim())
          .filter((l) => l && !l.startsWith("#"))
      : [],
  );
  const fresh = found.filter((k) => !baseline.has(k));
  const fixed = [...baseline].filter((k) => !found.includes(k));
  if (fixed.length) console.log(`note: ${fixed.length} baseline entr${fixed.length === 1 ? "y is" : "ies are"} translated now; remove them from scripts/i18n-untranslated.baseline`);
  if (fresh.length) {
    console.error(`FAIL: ${fresh.length} string(s) are still English in a non-English locale (translate them in packages/i18n/<module>/<locale>.json):`);
    for (const k of fresh.slice(0, 50)) console.error(`  ${k}`);
    return 1;
  }
  console.log(`OK: no new untranslated strings (known debt in baseline: ${baseline.size})`);
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(main(process.argv.slice(2)));
}
