#!/usr/bin/env bash
# Everything CLAUDE.md asks for before finishing, in one command: formatting, lints, tests, the
# generated TypeScript types and matching version numbers. `--fix` formats instead of checking.
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n\033[1m== %s\033[0m\n' "$*"; }

if [[ ${1:-} == "--fix" ]]; then
  step "cargo fmt"
  cargo fmt --all
else
  step "cargo fmt --check"
  cargo fmt --all --check
fi

step "TypeScript types from Rust"
cargo test --quiet -p hizir-core --features ts >/dev/null
cargo test --quiet -p hizir-desktop --features ts >/dev/null

step "cargo clippy"
cargo clippy --workspace --all-targets -- -D warnings

step "cargo test"
cargo test --workspace

step "frontend"
(cd app && bun run check && bun run lint && bun run test)

step "versions"
versions=$(scripts/version.sh)
echo "$versions"
if [[ $(echo "$versions" | awk '{print $2}' | sort -u | wc -l) -ne 1 ]]; then
  echo "version numbers differ; set them with scripts/version.sh X.Y.Z" >&2
  exit 1
fi

if [[ -n $(git status --porcelain -- app/src/lib/api/bindings) ]]; then
  step "note"
  echo "app/src/lib/api/bindings changed: commit the regenerated types."
fi
step "all checks passed"
