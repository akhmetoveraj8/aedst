// Compatibility entry for lefthook.yml only (hook-protected; its web-* commands
// still run `node scripts/check-color-literals.mjs` from apps/web/app). The gate lives in
// ../../shared/scripts/check-color-literals.mjs; every package.json, CI job and doc calls it
// there. Delete this file once lefthook.yml points at shared/scripts.
import "../../shared/scripts/check-color-literals.mjs";
