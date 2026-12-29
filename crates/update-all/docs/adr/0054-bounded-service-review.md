---
authority: canonical
owner: dev-tools/update-all
---

# ADR 0054: Bounded service restart review

status: proposed
verification: pending

## Context

A pending service restart selection could keep an otherwise finished run open for hours. Missing input appeared as an intentional skip. Elapsed task time included both review and restart attempts.

## Decision

Extend ADR 0051 with a separate review deadline. Keep the same inventory, selection controls, authorization and one-shot requests. Report waiting for the selection as a running task phase. A review without a timely answer defers eligible units with a command to review a fresh inventory later. Record inventory, review and execution times in the event journal alongside the existing run timing.

## Invariants

Only a submitted selection can authorize requests. A timeout, disconnect or missing interactive terminal never authorizes a restart. Explicit skips, manual exclusions and display managers remain skipped. Review prompts require both standard input and standard output to be terminals. The scheduler admits other ready work before service review, preserving the worker limit, dependencies and locks. When fail-fast is enabled, a deferral stops new work from starting. Cancellation retains the timing and completed unit observations. A unit job reported canceled by systemctl is a failed request with that diagnostic, distinct from cancellation of Update All under ADR 0027.

## Rejected alternatives

Automatic approval could disrupt running services. Counting user input time against a command timeout would change the time available for an authorized restart.

## Consequences and known limitations

A review can expire while another prompt owns the terminal. Reviewing later runs the selected package updater again before scanning. Older versions ignore the new review policy and can wait indefinitely. The canceled-job diagnostic requires the exact unit name and recognized systemctl message. Other failures retain their original evidence.

## Verification

- `service_review_defers_unanswered_or_disconnected_choices_and_never_replays_canceled_jobs`
- `service_review_stays_in_dashboard_and_a_single_quit_settles`
- `service_review_never_directly_restarts_a_configured_manual_unit`

## Runtime acceptance

Exercise an installed signed Linux build in an isolated terminal with simulated package, inventory and service providers. Verify ready work finishes first with one worker, a concurrent independent task finishes during review with two workers, an unanswered review and dashboard detachment defer the eligible units, and a fresh review restarts only selected fixtures once. Check the saved timings, unit outcomes and exit categories.

## Supersession conditions

Revisit if the provider gains structured job outcomes or reviews become resumable across runs.
