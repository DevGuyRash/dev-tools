---
authority: canonical
owner: dev-tools/update-all
---

# ADR 0055: Managed update observations

status: proposed
verification: pending

## Context

A generic operation report can legitimately describe a different product or a read-only operation. Both are insufficient to complete a selected managed update.

## Decision

The four built-in product updates require one JSON activation document for the selected product and update-apply operation. A successful managed result reports the running updater, public and PATH command observations, installed identity, authenticated candidate and observation time. A no-op requires matching before, candidate and installed versions. A recovery can change installation state without a version increase. Explicit absent and external ownership produce skipped rows. Keep generic read-only and failed-process observation handling under ADR 0045.

## Invariants

The Linux self-update uses apply on an existing installation. Each product retains its own authenticated release admission, writer lock, receipt, activation and rollback authority. PATH observations grant no installation rights. A callback's report describes its observations and does not authenticate the executable that produced it.

## Rejected alternatives

Inferring an upgrade from process success, treating an old status result as current, or using the PATH command as the writable destination would misrepresent the outcome or ownership.

## Consequences and known limitations

An older or custom callback without the required observations can no longer report a successful managed update. A pre-recovery version can be unknown. The observation time is a Unix timestamp in seconds. Paths describe the process and public command namespace when the callback reports its result.

## Verification

- `managed_callback_requires_the_selected_mutation_and_fresh_evidence`
- `real_managed_callbacks_observe_absence_external_ownership_and_shadowing`
- `truthful_operation_reports_preserve_observed_versions_and_change_uncertainty`

## Runtime acceptance

Use disposable native installations with signed older and newer versions for all four products. Verify ordinary activation, same-source repeat, shadowing, interruption, rollback and selection. Retain platform-specific qualification gates.

## Supersession conditions

Revisit if a common result schema carries the complete managed activation evidence or the catalog replaces per-product callbacks.
