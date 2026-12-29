---
authority: canonical
owner: dev-cache
---

# ADR 0152: Avoid overlapping explicit size scans on Linux

status: proposed
verification: Linux CLI overlap and interruption checked on disposable storage. Installed release pending.

## Decision

[ADR 0102](0102-dev-cache-scoped-status-and-single-pass-report.md) and [ADR 0103](0103-dev-cache-indexed-gc-size-observation.md) give each report and GC preview one payload traversal. Concurrent invocations can still duplicate the same disk reads. The existing collector and post-command guards serve other callers, create state when missing and must stay available for recovery during a preview.

On Linux, explicit CLI `report` and GC preview now compete for one nonblocking advisory flock on the existing runtime domain directory, opened read-only. Acquire it before progress and planning, and release it before writing the result. On contention, exit with Dev Cache's busy code 12 before starting the scan. JSON mode emits `{"complete":false,"error_kind":"scan-busy"}`. The stderr diagnostic includes the holder PID and short command name when the existing bounded Linux lookup can establish them. As with other contention diagnostics, this is a live hint and may reflect another program locking that directory.

This changes only the previous allowance for overlapping explicit scans. There is no new file or retained plan. The directory lock grants no mutation authority. Root and entry coordination, status, doctor, automatic maintenance, applied collection and library calls remain independent. The GC preview still requires its shared observation lease. Unsupported directory locking, non-Linux clients and earlier binaries retain independent scans. Scanner validation still decides whether the layout can be read. No filesystem call has a new hard deadline.

## Verification

With stderr paused at the first progress write of each command, the previous CLI allowed all four pairings of reports and previews to scan. With the guard, all four later callers returned busy with the correct PID, and status succeeded. SIGINT stopped the first GC preview by signal and the first report with cancellation JSON and exit 130. Both commands succeeded on retry. These checks used synthetic Linux roots and do not measure cold disk latency.
