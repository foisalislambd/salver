# Tools

Repo-wide scripts (build, device provisioning, release) live here, shared by all apps/packages.

- `check-release.sh [latest_version]` — the release gate as a local script: reads the
  semver on the first line of root `VERSION.md`, checks it matches
  `apps/mcp-npm/package.json`, compares it with the given (or the highest
  local `v*` tag) version, prints `release <version>` (exit 0) or
  `skip <version> <= <latest>` (exit 3). The GitHub release workflow runs the same
  comparison; higher = tag + Release + assets, same/lower = nothing.
