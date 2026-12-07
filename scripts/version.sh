#!/usr/bin/env bash
# The version lives in four files. `scripts/version.sh` prints them; `scripts/version.sh 0.1.7`
# sets all four (Cargo workspace, app/package.json, tauri.conf.json, the extension manifest).
set -euo pipefail
cd "$(dirname "$0")/.."

files=(app/package.json app/src-tauri/tauri.conf.json extension/manifest.json)
cargo_version() { sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml; }
json_version() { sed -n 's/^  "version": "\(.*\)",$/\1/p' "$1" | head -n 1; }

if [[ $# -eq 0 ]]; then
  echo "Cargo.toml: $(cargo_version)"
  for file in "${files[@]}"; do echo "$file: $(json_version "$file")"; done
  exit 0
fi

new=$1
if [[ ! $new =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "usage: scripts/version.sh [MAJOR.MINOR.PATCH]" >&2
  exit 2
fi
sed -i.bak "/^\[workspace.package\]/,/^\[/s/^version = \".*\"/version = \"$new\"/" Cargo.toml
for file in "${files[@]}"; do
  # Only the first top-level "version" (line 1 is "{", so the range never ends early).
  sed -i.bak "1,/^  \"version\": \".*\",$/s/^  \"version\": \".*\",$/  \"version\": \"$new\",/" "$file"
done
rm -f Cargo.toml.bak "${files[@]/%/.bak}"
cargo update --workspace --quiet
"$0"
