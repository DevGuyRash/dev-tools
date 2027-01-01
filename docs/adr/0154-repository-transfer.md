---
authority: canonical
owner: dev-tools
---

# ADR 0154 — Keep signed release identity stable across a repository transfer

## Context

The public repository moved to `DevGuyRash/dev-tools`. Existing signed manifests and installed clients require an exact artifact URL under `FutureDevGuys/dev-tools`. Rewriting an artifact URL changes the bytes the publisher signed.

## Decision

Query releases and publish from the personal repository. Fetch release metadata from its current download endpoint when a list lacks asset URLs. Keep the exact original artifact URL policy for signed manifests and verify the downloaded bytes before accepting them. Preserve the old namespace and GitHub redirects while installed clients depend on them.

## Verification and retirement

Run the release verification, publication and signed update fixtures. Compare the same published asset through both URL paths. Keep the release host's fetch and push remotes on the personal repository. Before retiring the old namespace, qualify a separate transition covering installed clients, offline rollback, signed metadata and bootstrap consumers on each supported platform.
