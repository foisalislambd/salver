# npm publishing — `salver-mcp`

The npm package is a **launcher only**: `npx -y salver-mcp` downloads the
real Rust binary from this repo's GitHub Releases and runs it. The package
lives in `apps/mcp-npm/` and its `version` must always equal root
`VERSION.md` (the release workflow fails the release if they drift).

## First publish (one time, by the maintainer)

npm's current policy blocks brand-new packages from token/CI publishing —
the first publish must be done by a human logged in as the account owner
(the same wall Taboot hit). Steps:

1. Download `salver-mcp-<version>.tgz` from the
   [latest GitHub release](https://github.com/foisalislambd/salver/releases/latest)
   (the release workflow packs it automatically).
2. On your own machine:
   ```bash
   npm login
   npm publish salver-mcp-<version>.tgz --access public
   ```
3. Verify: https://www.npmjs.com/package/salver-mcp shows the version.

## Trusted publishing (so every later release auto-publishes)

1. On npmjs.com → package `salver-mcp` → **Settings → Trusted Publisher**
   → GitHub Actions: owner `foisalislambd`, repo `salver`,
   workflow `release.yml`.
2. In the GitHub repo → Settings → Secrets and variables → Actions →
   **Variables** → add `NPM_PUBLISH` = `true`.
3. From then on, every release (VERSION.md bump) runs the `publish-npm`
   job, which publishes with OIDC provenance — **no npm token exists
   anywhere**, which is exactly how it should be.
