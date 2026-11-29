#!/usr/bin/env bash
# One-time GitHub-side protection for a clone of this template (docs/agent/github-setup.md).
# The repo's hooks and regex guards are hints for agents; the real gate is here:
#   - main: pull requests only, one approving review, CODEOWNERS review, stale approvals
#     dismissed, linear history, no force-push or deletion, required status checks;
#   - the labels the ai-task workflow reads (spec-approved, frozen-exception, ai-task, apps/*);
#   - the ai-task environment (add required reviewers in the web UI afterwards).
# Needs `gh auth login` with admin rights on the repository. Safe to re-run.
set -euo pipefail

repo="${1:-$(gh repo view --json nameWithOwner -q .nameWithOwner)}"
echo "Protecting $repo"

# Required check: pr-gate (.github/workflows/pr-gate.yml) runs on every PR and waits for every
# workflow the path filters started for the head commit, so path-filtered workflows never leave a
# required check pending forever. Frozen platforms are manual-only (docs/content/status.md).
checks='[{"context":"pr-gate"}]'

ruleset=$(cat <<JSON
{
  "name": "main",
  "target": "branch",
  "enforcement": "active",
  "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
  "rules": [
    {"type": "deletion"},
    {"type": "non_fast_forward"},
    {"type": "required_linear_history"},
    {"type": "pull_request", "parameters": {
      "required_approving_review_count": 1,
      "dismiss_stale_reviews_on_push": true,
      "require_code_owner_review": true,
      "require_last_push_approval": true,
      "required_review_thread_resolution": true
    }},
    {"type": "required_status_checks", "parameters": {
      "strict_required_status_checks_policy": true,
      "required_status_checks": $checks
    }}
  ]
}
JSON
)

existing=$(gh api "repos/$repo/rulesets" -q '.[] | select(.name=="main") | .id' || true)
if [ -n "$existing" ]; then
  printf '%s' "$ruleset" | gh api -X PUT "repos/$repo/rulesets/$existing" --input - >/dev/null
else
  printf '%s' "$ruleset" | gh api -X POST "repos/$repo/rulesets" --input - >/dev/null
fi
echo "ruleset main: ok"

label() { gh label create "$1" --repo "$repo" --color "$2" --description "$3" --force >/dev/null; }
label ai-task          5319e7 "Picked up by the ai-task workflow"
label spec-approved    0e8a16 "A maintainer approved the AI-written spec; implementation may start"
label frozen-exception d93f0b "Run the ai-task on a frozen platform anyway (Core first)"
for app in server web android apple desktop gateway; do
  label "apps/$app" c5def5 "Scope: apps/$app"
done
echo "labels: ok"

gh api -X PUT "repos/$repo/environments/ai-task" >/dev/null
echo "environment ai-task: ok (add required reviewers: Settings > Environments > ai-task)"
