#!/usr/bin/env node
// One source for the verification status: docs/agent/status.json.
//   node scripts/status-sync.mjs          render `summary` into every file below, between the markers
//   node scripts/status-sync.mjs --check  fail when a copy differs from status.json (task check:status)
//
// The status used to be written by hand in five places (CLAUDE.md, AGENTS.md, docs/agent/rules.md,
// docs/agent/INDEX.md, the SessionStart hook) and drifted: the hook said Desktop was never compiled
// while CLAUDE.md said it was verified on Windows. Now the hook prints `session_start` from the JSON
// and the docs carry a generated copy of `summary`.
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const START = "<!-- status:start (generated from docs/agent/status.json by scripts/status-sync.mjs; do not edit) -->";
const END = "<!-- status:end -->";
export const TARGETS = ["CLAUDE.md", "AGENTS.md", "docs/agent/rules.md"];

export function loadStatus(root = ROOT) {
  const status = JSON.parse(readFileSync(path.join(root, "docs/agent/status.json"), "utf8"));
  for (const key of ["summary", "session_start", "updated"]) {
    if (typeof status[key] !== "string" || !status[key].trim()) throw new Error(`docs/agent/status.json: "${key}" must be a non-empty string`);
  }
  return status;
}

/** Replaces the marked block of text with the summary; returns null when the file has no markers. */
export function render(text, summary) {
  const i = text.indexOf(START);
  const j = text.indexOf(END);
  if (i < 0 || j < i) return null;
  return `${text.slice(0, i)}${START}\n${summary}\n${text.slice(j)}`;
}

function main(argv) {
  const check = argv.includes("--check");
  const { summary } = loadStatus();
  const problems = [];
  for (const rel of TARGETS) {
    const file = path.join(ROOT, rel);
    const text = readFileSync(file, "utf8").replaceAll("\r\n", "\n");
    const next = render(text, summary);
    if (next === null) {
      problems.push(`${rel}: no status markers (${START} ... ${END})`);
      continue;
    }
    if (next === text) continue;
    if (check) problems.push(`${rel}: status block differs from docs/agent/status.json (run node scripts/status-sync.mjs)`);
    else writeFileSync(file, next);
  }
  if (problems.length) {
    console.error(problems.join("\n"));
    return 1;
  }
  console.log(check ? "OK: status copies match docs/agent/status.json" : "status blocks rendered");
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(main(process.argv.slice(2)));
}
