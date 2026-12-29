---
authority: canonical
owner: dev-tools
---

# ADR 0153: Reuse a bounded release listing within one managed update run

status: proposed
verification: pending

## Context

A normal run can invoke four independent managed product updaters in sequence. Each callback previously downloaded the same paginated release listing. A valid signature for an earlier release could also satisfy a request for a newer tag because Update All discarded the selected version.

## Decision

A shared release index fetches all pages under the existing limits and resolves each product independently. The existing single-product API uses that same selector. Update All retains the selected version through authentication and rejects a different signed version before admitting history or activating a payload. Explicit root and manifest URL pairs retain their independent contract.

Linux ordinary runs can carry canonical metadata locations from one successful managed callback to later selected callbacks. The supervisor retains at most one bounded set of untrusted routes in memory. Its private child environment carries the listing identity, start time, product and canonical asset locations. The reader checks the immediate parent, source, age, product, version and asset names at use. The window is less than 60 seconds from the start of discovery. Missing, ambiguous, noncanonical or expired locations fall back to ordinary independent resolution. The listing represents a single discovery interval, with no guarantee of an atomic snapshot across GitHub pages.

## Invariants

No callback takes release or installation authority from another callback. Each verifies its own metadata, artifact and receipts under its writer lock. Explicit metadata overrides, direct commands, offline operations and local observations do not consult the run's routes. Catalog selection, supervision, deadlines, ordering and writer ownership remain unchanged. The supervisor continues resolving the public updater after self-replacement. A later run starts without any prior locations.

## Rejected alternatives

A persistent index could mask releases across invocations. Sharing a verified manifest or one product's writer custody across products would collapse independent authority. A separate discovery command would impose work before individual eligibility checks.

## Consequences and known limitations

When a callback fails, no new route set is admitted from it. A subsequent callback may fetch the list again. Unknown or older consumers can ignore the optional environment value. The test source replaces the HTTPS transport and embeds a fixture trust root only in the harness-free test executable. It signs native releases locally and records individual request counts and phase timings. This fixture does not qualify production networking or add platform support.

## Verification

- `one_fresh_listing_routes_products_independently_across_all_pages`
- `routes_expire_and_cannot_cross_product_or_release_sources`
- `cargo test --locked -p update-all --test signed_ordinary` exercises interruption, full upgrade and repeat, mismatched tag, invalid metadata, selection and offline rollback.

## Runtime acceptance

Compare the real Linux updater and predecessor in disposable homes with authenticated published inputs. Verify each public command, receipt and run artifact after upgrade and immediate repeat. Keep the independent release and platform acceptance gates.

## Supersession conditions

Revisit if the release host supplies an authenticated channel index or the updater replaces per-product callbacks with a different orchestration boundary.
