0.2.0

<!--
Release source of truth. The release workflow (.github/workflows/release.yml)
reads the version on the first line of this file:

- If this version is HIGHER than the latest GitHub release tag, pushing to
  main creates a GitHub Release with tag `v<version>` and built assets.
- If it is the SAME or LOWER, nothing is released.

To cut a release: bump the number, merge to main. That is all.
-->
