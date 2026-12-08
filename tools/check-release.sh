#!/usr/bin/env bash
# Decide whether VERSION.md warrants a release.
#
# Usage: tools/check-release.sh [latest_released_version]
#   latest defaults to the highest v* git tag in this repo (0.0.0 if none).
# Output: prints "release <version>" or "skip <version> <= <latest>".
# Exit code: 0 = release, 3 = skip. Anything else is an error.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(grep -Eo '[0-9]+\.[0-9]+\.[0-9]+' VERSION.md | head -n1 || true)
if [ -z "${version:-}" ]; then
  echo "error: no semver found in VERSION.md" >&2
  exit 1
fi
pkg=$(grep -o '"version": *"[^"]*"' apps/mcp-npm/package.json | head -1 | cut -d'"' -f4 || true)
if [ "$pkg" != "$version" ]; then
  echo "error: apps/mcp-npm/package.json version ($pkg) != VERSION.md ($version)" >&2
  exit 1
fi

latest="${1:-}"
if [ -z "$latest" ]; then
  latest=$(git tag -l 'v[0-9]*' 2>/dev/null | sed 's/^v//' | sort -V | tail -n1 || true)
  latest="${latest:-0.0.0}"
fi

highest=$(printf '%s\n%s\n' "$latest" "$version" | sort -V | tail -n1)
if [ "$version" != "$latest" ] && [ "$highest" = "$version" ]; then
  echo "release $version"
  exit 0
fi
echo "skip $version <= $latest"
exit 3
