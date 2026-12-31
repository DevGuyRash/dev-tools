# Explicit native container build cache

**Availability: disabled in default/stable builds; experimental source builds only. Qualification status: native Docker acceptance is partial and installed-release qualification is NOT RUN.** The command has a deliberately narrow source contract; source tests and fake socket responses do not establish supported native operation. Rootful and rootless qualification are separate gates.

`dev-cache container-cache` inspects a selected engine's native build cache and can request removal of explicitly selected eligible records. The engine owns the storage throughout. This command does not use the Dev Cache root, filesystem GC, automatic maintenance, intercepts, Docker CLI, Buildx, Docker contexts or Docker configuration. It creates no temporary directories. [ADR 0099](adr/0099-explicit-native-container-build-cache.md) owns the protocol and authority boundary.

## Build-time guard

The product-owned Cargo feature `experimental-container-cache` is off by default. Without it the native adapter is not compiled, the command is absent from help and all generated completions, and preview/apply invocations fail with invalid-invocation exit 2 before configuration or provider contact. Environment variables and runtime flags cannot enable it. `dev-cache build-info --json` reports `native_container_cache: "disabled"` or `"experimental-unqualified"` as an additive observational field; this is not a signed release-schema extension or an acceptance result.

The stable Release Admin recipe continues to build default features only. Do not use `--all-features` or enable this feature for stable release construction. Native acceptance requires a separately identified experimental binary, built and tested explicitly:

```text
cargo build -p dev-cache --locked --features experimental-container-cache
cargo test -p dev-cache --locked
cargo test -p dev-cache --locked --features experimental-container-cache
```

The default test lane verifies the absence and zero-contact boundary. The experimental lane retains protocol, locality and failure tests; it does not qualify Docker. [ADR 0104](adr/0104-dev-cache-experimental-native-cache-gate.md) owns this availability guard. Enabling a stable capability requires a separately reviewed decision and the native evidence below; disabling it does not waive other Dev Cache release gates.

## Experimental command

Preview an explicitly selected Linux Unix-socket endpoint for Docker Engine:

```text
dev-cache container-cache docker --socket /absolute/path/docker.sock --json
```

Apply only after the preview establishes local-daemon attestation, choosing IDs and retaining the engine identity:

```text
dev-cache container-cache docker --socket /absolute/path/docker.sock \
  --apply --engine-id ENGINE_ID --storage-root /native/docker/root \
  --privilege-domain rootless --cache-id CACHE_ID --json
```

Use `--privilege-domain rootful` for a rootful engine. Repeat `--cache-id` for at most 32 distinct IDs. Apply requires all identity options and at least one ID. Paths must be absolute; the socket is a filesystem Unix socket, never a context name, URL, SSH destination or TCP endpoint. `--storage-root` is the expected native `DockerRootDir` identity; it is not a directory that Dev Cache may inspect or delete.

The fixed API is 1.51. The provider must identify as Linux Docker Engine and advertise an API range containing that version. Other provider implementations are not admitted merely because they accept Docker-shaped API requests. `dev-cache container-cache podman --json` reports unsupported without provider contact. Non-Linux operation is also unsupported.

Preview requests native observations only and leaves Dev Cache routing/configuration/root state untouched. It does not initialize or repair either product's storage. An unavailable or permission-denied socket is an error; the command does not discover another socket, elevate privileges, start an engine or alter its permissions.

## Local-daemon admission

A Unix socket can lead to an SSH/socat forwarding process instead of a local engine. Preview therefore reports `backend_locality` as `verified-local-dockerd` or `unverified`, separately from native engine identity, with a nullable `daemon_executable` path. Read-only accounting through an unverified endpoint does not authorize apply.

Apply requires positive native peer-executable evidence. The product uses the socket peer's PID/UID/GID, reads `/proc/PID/exe`, and verifies a root-owned ELF executable named `dockerd` through the existing held-executable custody checks. Executable and path ancestors must be root-owned and not group/world-writable. Links are rejected; product validation also rejects root-owned sticky writable directories, including `/tmp`, which the shared foundation can otherwise admit. The retained device/inode must match the peer executable target. Each connection rechecks the evidence; changed proof or scope stops further work.

If the executable cannot be read or proven, or the peer is a forwarding process, locality remains unverified and apply reports `blocked`, exiting 3 with `native-daemon-locality-unverified` before any POST. It first completes the three initial version, scope and accounting GETs, retaining useful read-only observations in the rejection result. The locality gate applies even if selected IDs are already absent. There is no trust flag, helper or automatic elevation. Docker-group access to a rootful socket does not guarantee permission to inspect the rootful peer's executable; such access may support preview only. Rootless use can qualify with a readable vendor-installed root-owned `dockerd`, but a user-owned installation cannot qualify for apply under this contract. Do not change ownership or weaken procfs/security settings merely to make a test pass. [Linux peer credentials](https://man7.org/linux/man-pages/man7/unix.7.html), [procfs executable access](https://man7.org/linux/man-pages/man5/proc_pid_exe.5.html).

Inherited or systemd socket-activated listeners can expose their original listening process's credentials rather than `dockerd`'s. When that prevents positive daemon attestation, apply remains blocked. Initial native acceptance uses a listener created directly by the qualified daemon; socket activation needs separate qualification and cannot bypass the same predicate.

The attestation trusts the root-administered executable and local process boundary. It does not establish signed-vendor provenance, defeat a compromised trusted daemon/root administrator or prove that native storage is on a local filesystem. Engine ID, root, privilege domain and record eligibility remain independent required checks.

## Selection and accounting

Native accounting exposes record identity, type, use/shared state and size. Known `regular`, `source.local`, `source.git.checkout` and `exec.cachemount` records may be eligible when inactive and unshared. Unknown types, active/shared records and unsafe or ambiguous responses cannot authorize deletion. Required identity and accounting fields must be present and correctly typed. An explicit native `BuildCache: null` is an empty cache list; missing `BuildCache` is invalid. Unknown or unavailable byte counts are never presented as a successful zero-byte observation.

Pass `--cache-id ID` during preview to see just what those IDs account for. `before.reclaimable_record_bytes_estimate` still covers the whole engine. The additional `selection` object lists the requested IDs as `eligible_cache_ids`, `protected_cache_ids` or `missing_cache_ids`. Its `eligible_record_bytes_estimate` counts only the eligible requested records. If any requested record is protected, `selection.blocked` is true and `selection.reclaimable_record_bytes_estimate` is null: apply would reject the whole selection. Otherwise that estimate equals the eligible sum; missing IDs contribute nothing. For example, selecting a 7-byte eligible record does not include a separate unselected 29-byte record: the selection estimates 7 bytes, not 36. These are record sizes, not measured free space or permission to apply. Previews without IDs and apply reports omit `selection`.

Apply freshly observes the expected engine and selected records. A present-but-ineligible selection rejects the complete selection before mutation. An ID already absent from valid current accounting is a clean no-op and receives no POST. Repeating a successful apply whose IDs are all absent therefore completes with `changed=false`. Each selected eligible record receives one constrained native prune. Each fixes `all=false`, anchors the ID as an exact regex, matches the current allowed type and requires the native `private` presence predicate. For example, the unencoded filter object for one observed `source.local` record is:

```json
{"id":{"^g41agepgdczekxg2mtw0dujsv$":true},"type":{"source.local":true},"private":{}}
```

The adapter encodes this object into the query string. It never accepts arbitrary filter text. The empty `private` map is intentional: Moby maps it to a presence test. Boolean-looking equality strings such as `shared=false`, `inuse=false` or `private=true` do not implement these native presence predicates. Native reference locking supplies the final active-record check and `all=false` excludes shared/internal/frontend records. Engine-internal paired records and unreferenced metadata remain subject to native cleanup semantics. [Moby translation](https://github.com/moby/moby/blob/v28.3.3/builder/builder-next/builder.go), [BuildKit pruning](https://github.com/moby/buildkit/blob/v0.23.2/cache/manager.go).

The JSON result uses `dev-cache-native-cache-v1`. It separates before/after observations, selected and provider-reported deleted IDs, reclaimed bytes, and confirmed versus uncertain mutation. Summed eligible record sizes are an estimate, not a guarantee of physical disk recovery. Shared-byte accounting is separate. Successful provider deletion evidence survives a later observation failure. A partial batch is not rolled back; an interrupted or failed POST may already have changed native state. Such a result stops further mutation and must not be interpreted as a clean no-op. Review a fresh preview before deciding what to do next.

If the provider reports an ID deleted but it remains in the post-observation, the result fails scope verification while retaining `changed=true`. If a selected record remains eligible after a successful native no-deletion response, the result is `incomplete`, with `native-prune-deferred` and exit category 3. A record that became active or shared is preserved and can complete with its newly observed abstention. This distinguishes a satisfied selection, protected state and unfinished eligible work.

Images, containers, volumes, native engine directories and unrelated Buildx builders are outside this command. It neither relocates their data nor issues general prune operations. Independent builds and native automatic GC can change accounting concurrently; snapshots are not global engine locks.

## Transport limits

The product opens the explicit Linux Unix socket directly. Socket inode/owner and native peer PID/UID/GID observations bind successive connections; changed custody fails closed. It sends fixed HTTP/1.0 requests and accepts bounded close-delimited JSON responses. It does not resolve IP/DNS destinations, negotiate TLS, follow redirects, accept compressed responses or provide a general HTTP client. Unsupported framing and malformed/truncated responses fail closed. The write side remains open through response completion, avoiding premature native request cancellation.

Socket-protocol work has a 120-second deadline, initialized after the initial socket canonicalization and custody checks; each GET has a deadline of at most 20 seconds within the remaining budget, and response capture is limited to 8 MiB. Connection, write and read waits are bounded to 100 milliseconds so cancellation and remaining deadlines can be checked. These deadlines and cancellation checks do not interrupt synchronous filesystem/procfs or executable-custody calls, so they do not guarantee a hard wall-clock limit for the whole command. Ctrl-C requests orderly interruption; after mutation starts it cannot establish that the daemon stopped or rolled back. The only product-generated requests are:

- `GET /version`
- `GET /v1.51/info`
- `GET /v1.51/system/df?type=build-cache`
- `POST /v1.51/build/prune?all=false&filters=...` with the fixed predicate above

Ambient `DOCKER_HOST`, `DOCKER_CONTEXT`, Docker/Buildx configuration, proxy variables and CLI hooks do not participate. Stable local socket custody and matching native API fields alone do not prove backend locality; mutating requests additionally require the local-daemon admission above.

## Disposable native acceptance

The [Docker 29.10.2 fixture](#docker-29102-fixture) covers part of this procedure. Never run it against a workstation engine. Use an explicitly disposable Linux VM with no host engine socket, host data-directory mounts, credentials, unrelated workloads or external network access. Pre-provision trusted runtime prerequisites separately. Do not install software, change services, grant permissions or change host security settings as an implicit part of testing.

Record the candidate source commit, binary digest and build information (including `native_container_cache: "experimental-unqualified"`), explicit feature selection, OS/kernel/architecture, Docker Engine version/build, BuildKit dependency, storage driver, rootful/rootless mode, peer executable identity and locality result. The source-reviewed reference is Docker Engine 28.3.3, API 1.51, with BuildKit 0.23.2. Other engine versions and storage backends need their own recorded qualification; a successful HTTP response alone does not establish compatible filter semantics or local-daemon admission.

### Rootful setup

Use a fresh private directory such as `/run/dev-cache-native-acceptance`, mode 0700, inside the disposable VM. The fixture owns its `data`, `exec`, `run` and `fixture-contexts` children. Its `daemon.json` contains:

```json
{"features":{"containerd-snapshotter":false},"builder":{"gc":{"enabled":false}}}
```

Start the pre-provisioned daemon by its verified absolute executable path with these explicit arguments, expanding `R` to the fixture's absolute private directory:

```text
--config-file R/daemon.json
--data-root R/data
--exec-root R/exec
--pidfile R/run/dockerd.pid
--host unix://R/run/docker.sock
--storage-driver overlay2
--bridge none
--iptables=false
--ip6tables=false
--ip-forward=false
--ip-masq=false
--userland-proxy=false
```

There must be no other daemon or external containerd endpoint in the VM. Do not supply a host containerd socket or TCP listener. Disabling automatic builder GC makes record-survival assertions attributable to the test. The network options avoid implicit bridge/firewall changes within this isolated fixture. They are not a substitute for the VM boundary. Docker documents independent data/exec/config/pid/socket paths for multiple-daemon isolation. [Daemon options](https://docs.docker.com/reference/cli/dockerd/).

Observe the native engine ID and require `DockerRootDir` to equal the fixture data root. Require a valid `SecurityOptions` observation without `name=rootless`. The daemon must run the pre-provisioned root-owned ELF `dockerd` through root-owned admitted ancestors, and the test caller must already have permission to read its procfs executable evidence. Require verified backend locality before deletion cases. Run a separate nonprivileged socket-access case to confirm preview-only behavior when procfs evidence is unavailable. Stop immediately if any scope differs or prerequisite is missing; never fall back to an existing daemon or grant new access implicitly.

### Rootless setup

Use a separate fresh VM or reset disposable VM and a dedicated pre-provisioned unprivileged user. The official rootless launcher and its required user-namespace/runtime prerequisites must already exist. Give the run separate private absolute HOME, XDG_RUNTIME_DIR, daemon config, data, exec, pid and socket paths. Start only its test daemon through the official rootless launcher with the equivalent explicit isolation arguments and a qualified storage driver. Do not run the installation/setup tool, enable a user service or modify sysctls during this test. [Rootless runtime guidance](https://docs.docker.com/engine/security/rootless/tips/).

Require `name=rootless` in the decoded native security options and the expected engine ID/root. The peer must execute a pre-provisioned vendor root-owned ELF `dockerd` with readable procfs evidence and admitted root-owned ancestors. Require verified backend locality for deletion cases; a user-owned daemon installation is a negative read-only case, not a reason to weaken admission. Repeat the entire acceptance matrix. A rootful result does not qualify rootless behavior; an overlay2 result does not silently qualify another storage driver or the containerd image store.

### Offline fixtures

Prepare fixture data through a separate test-only direct Engine API client. This setup client may use fixture-creation endpoints; those endpoints must never enter the product adapter's allowlist. The product itself requires neither that client nor a Docker CLI.

1. Submit at least two distinct tar contexts containing `FROM scratch`, `COPY payload /fixture`, and independent payload bytes. For the 28.3.3 reference procedure, use BuildKit `version=2`, `networkmode=none` and `outputs=[{"type":"cacheonly"}]` on the native build endpoint. For Docker 29.10.2 use the [fixture below](#docker-29102-fixture) instead. This requires no pull, registry, external Dockerfile frontend or Buildx plugin. Positively observe at least one eligible selected record and one independent unselected sentinel.
2. Submit a separate scratch build with native image export to create an image and shared-cache sentinel. Record its image identity. Create explicitly named fixture-only container and volume sentinels through the setup client, then record their identities and payload checksums where applicable.
3. For active-reference testing, copy a trusted static fixture executable into a scratch context and keep a native build running in an explicit bounded wait with `networkmode=none`. Positively observe active cache records before attempting the negative case. Stop that fixture through its own bounded setup controller after the assertion.
4. Capture complete exposed cache/image/container/volume inventories. Missing expected eligible, shared or active states invalidate setup; never compensate by relaxing filters or using a broad prune.

### Docker 29.10.2 fixture

On rootful Docker 29.10.2 (`d47b472234`, overlay2), the reference `cacheonly` request returned HTTP 500 with `exporter "" could not be found`. For steps 1 and 2 above, use the separate setup client in the isolated VM as follows. Never add these requests to Dev Cache.

1. Start with empty accounting. Build three scratch contexts as above, each with a different payload such as `payload-1`, `payload-2` and `payload-3`, each followed by a newline. Send each tar as `application/x-tar` to `POST /v1.51/build?version=2&networkmode=none&t=fixture1`, changing the tag for each build. Omit `outputs`. Check each build for errors and confirm its image exists.
2. Immediately after each of the first two builds, delete only that freshly created fixture image through the setup client (`DELETE /v1.51/images/fixture1`, then `fixture2` after its build). Preview after each deletion and record the new eligible regular record for that payload. Keep the first ID for selection and the second as an unselected sentinel. The two payloads have the same size, so use the inventory differences to distinguish them.
3. Keep `fixture3` and verify a shared record appears. Create the named volume `sentinel` and a stopped container `keeper` from `fixture3` with command `/fixture`, network mode `none` and bind specification `sentinel:/mnt`. Compare image and container IDs, volume names and the checksum of the container's archived `/fixture` contents before and after the selection tests. Continue with the remaining fixtures and matrix for qualification.

A partial offline run on Linux 6.18.71-2-lts x86_64 used the direct `/usr/bin/dockerd` listener and API 1.51. The engine advertised 1.40–1.57, an empty platform name and the Moby v2 module described in ADR 0099. Preview reported `verified-local-dockerd`. A rootless expectation failed with exit 4, and including the shared record blocked the selection with exit 3. Applying just the first ID removed that ID alone, leaving eight others. The eligible estimate fell from 30,875 to 30,865 bytes and the engine reported 10 bytes reclaimed. Repeating the apply returned exit 0 with `changed=false`. The image, container, volume name and container payload checks matched.

This was a debug build of Dev Cache 0.1.16 with `experimental-container-cache` on base `791398d` plus the provider recognition change in #241 (binary SHA-256 `0a44380a59f1d34c31c1ae06c6a619ddb7ae722000f9ba6c482a4a28dafd51fa`). Build info reported `experimental-unqualified` and unknown source revision. The embedded BuildKit version was unconfirmed. That run did not cover active builds or interrupted batches.

### Active builds and interrupted batches on Docker 29.10.2

Start the rootful fixture above in a fresh offline VM per storage driver. Pause before the first apply. For VFS change only `--storage-driver overlay2` to `--storage-driver vfs`. Confirm the reported driver. A bare initramfs can reject the runtime's `pivot_root`. Use a normal guest root filesystem or switch to a root-owned mode 0755 tmpfs root before starting the daemon. Keep the fixture directory at mode 0700.

Use a guest-only setup controller and trace the experimental CLI directly with `strace -s 500 -e trace=sendto,recvfrom -o TRACE`. Verify request order and complete writes in each trace. The injection counts below assume one send per request, three initial GETs (version, info and accounting), then three fresh GETs and a POST per eligible ID. If the sequence differs or the expected interleaving is missing, the run proves nothing about the race. Never proxy the socket or change daemon attestation.

1. Before removing the first eligible ID, run preview and its otherwise valid apply as guest UID/GID 65534 with supplementary groups cleared. Expect exit 3, `native-permission-denied`, null scope and accounting, and no change. This tests directory access denial. The separate socket-accessible, unreadable-procfs case is covered below on overlay2 and VFS. Complete the exact deletion and repeat as the original caller.
2. Build a scratch image with `COPY hold /hold`, using a trusted static executable that waits 12 seconds then exits successfully. Delete only this new image. Require one eligible regular ID matching the exact executable size. The tar context can produce another large record, so taking the first large ID is unsafe. Preserve the executable and its metadata for the next build.
3. Apply just this ID with the extra trace option `-e inject=sendto:delay_enter=4s:when=7`. After the sixth GET and before the delayed POST, launch a second build with the identical COPY followed by `RUN ["/hold"]`. Bound the build request to 20 seconds. Poll preview for up to 50 attempts, 50 ms apart, for the same ID becoming active. Confirm `InUse=true` and `Shared=false` through the setup client's `GET /v1.51/system/df?type=build-cache`. Require a blocked selection preview with the ID protected. While it is still active, trace a separate apply selecting the second eligible payload first and the active ID second. Expect exit 3, `cache-record-not-eligible`, no change and zero POSTs.
4. Require the delayed POST to target that same previously eligible ID. Check for a native no-deletion response, exit 0, `changed=false` and the ID still active in post-accounting. Confirm the build succeeds and exports its image. Remove only that new image and compare the original sentinels.
5. Repeat the first payload procedure with `payload-4`, `payload-5` and `payload-6` (each newline terminated). Record each new eligible 10-byte regular ID by set difference after deleting its fixture image. Capture native cache IDs and apply these three IDs in creation order with `-e inject=sendto:signal=SIGINT:delay_exit=1s:when=11`. This lets the second POST reach the daemon while interrupting the caller before it consumes that response.
6. Verify a confirmed first deletion, a complete second POST, SIGINT and no third POST. Require exit 130, `cancelled`, `changed=true`, `mutation_uncertain=true`, only the first ID confirmed, 10 confirmed bytes reclaimed and null post-accounting. Check fresh native and CLI inventories independently. The first ID must be absent. The third and unrelated IDs must remain. Record whether the second disappeared. Never infer that from cancellation or retry the batch automatically. Recheck the image, container, volume name and archived payload checksum.

On source `e97059c`, a debug build of Dev Cache 0.1.16 with `experimental-container-cache` (SHA-256 `cc407266672551efc1bd1f1076f61ded6cd9aef58e32dcdc07b9af15e7539636`) reported `experimental-unqualified` and unknown source revision. Separate offline Linux 6.18.71-2-lts x86_64 VMs used rootful Docker 29.10.2 (`d47b472234`), the direct verified `/usr/bin/dockerd` listener, API 1.51 and strace 7.4. Both overlay2 and VFS passed these checks. Docker returned `CachesDeleted: null` and zero reclaimed bytes for the active 772,200-byte record. Both interrupted batches actually removed the first two IDs. The CLI confirmed only the first and correctly reported uncertainty. All original sentinels survived.

Native coverage on these two drivers includes preview, local daemon admission, exact deletion, unselected isolation and already satisfied selections. Partial coverage includes wrong scope (initial mismatch), invalid selection (shared and active records), post-observation truth and native race (newly active record), partial results and cancellation (Ctrl-C after the second complete POST), and permissions (directory denial). The other variants of those cases are NOT RUN.

### Additional Docker 29.10.2 guest results

The following runs used separate experimental debug builds. The linked reports identify the binaries and describe the checks for each run.

| Guest | Observed behavior |
| --- | --- |
| [Rootful VFS, preview and refusal](https://github.com/FutureDevGuys/dev-tools/issues/41#issuecomment-8232509694) | Fifteen cases issued 24 reads and no prune requests. Ambient settings did not redirect preview. Selecting a shared record blocked the entire request. Podman preview and apply refused before contact. |
| [Rootful VFS, changed socket](https://github.com/FutureDevGuys/dev-tools/issues/41#issuecomment-8246020497) | A socket change before pruning left all nine records intact. After one confirmed deletion the command reported that ID and 10 bytes reclaimed, then stopped. When the response [could not be confirmed](https://github.com/FutureDevGuys/dev-tools/issues/41#issuecomment-8246056424), the command reported uncertainty and claimed no deletion. |
| [Rootless overlay2 and VFS](https://github.com/FutureDevGuys/dev-tools/issues/41#issuecomment-8247767834) | Both drivers passed preview, refusal, selected cleanup, repeat, interruption and socket-change checks. With a user-owned copy of the daemon, preview succeeded and apply returned exit 3. The binary reported no verified source revision. |

These runs provide partial coverage of the [acceptance matrix](#acceptance-matrix). The containerd image store, the reference engine and installed-release acceptance remain unverified. The embedded BuildKit version remains unconfirmed. The command stays disabled in stable builds.

### Socket access without readable daemon identity

In a separate offline VM per driver (overlay2 and VFS), give a disposable guest account access to the fixture daemon's direct Unix socket only within that VM. Docker socket access is powerful. Never change access to an existing host socket for this test. Keep the root-owned fixture directory `R` at mode 0700 and retain procfs protections. Create a separate root-owned directory `/run/dc-test` at mode 0755. Replace the earlier listener argument with `--host unix:///run/dc-test/docker.sock` and use `/run/dc-test/docker.sock` for every client in this case. Confirm the guest account can read the engine ID through the socket but cannot read `/proc/<dockerd-pid>/exe`. Stop if either condition fails.

1. Use the fixture above to select one eligible 10-byte regular record. Record the cache inventory, image, container, volume and payload sentinels and the verified root preview.
2. As the guest account, trace preview and apply separately with the same socket and ID. Supply the matching engine ID, storage root and rootful domain for apply. Each call must issue three GETs and zero POSTs. Require the same accounting as the root preview, `backend_locality=unverified` and a null daemon executable. Preview exits 0. Apply exits 3 with `native-daemon-locality-unverified`, no deleted IDs, no change and no uncertain mutation.
3. Compare the complete native cache records sorted by ID and recheck all sentinels. As the verified root caller, apply the same selection. Require one POST, exactly the selected ID removed, 10 bytes reclaimed and all sentinels preserved.

All three steps passed on Linux 6.18.71-2-lts x86-64, rootful Docker 29.10.2, API 1.51 and overlay2. The guest used UID and GID 1200 with no supplementary groups and the root-owned mode 0660 socket `/run/dc-test/docker.sock` in that group. Dev Cache 0.1.16 was an experimental debug build at `20d9b8e` (SHA-256 `4583a233c2e5ef3229ba2639de26ce9b4f4d6745d8b697d306fd2ca17305ea10`). Build info reported `experimental-unqualified` and unknown source state.

The same three steps passed in a fresh VFS guest with the same kernel, engine, socket and account settings. All nine records survived the refused apply. The verified caller removed only the selected record and reclaimed 10 bytes. The experimental Dev Cache 0.1.16 debug build at `925d003` had SHA-256 `d5463bdafb9cca9e24232802d70903e0e70f9d408085637d32b28b6a9c292220`. The build log established the revision. The binary reported `experimental-unqualified` with unknown source revision and state.

### Podman 6.2.1 cache accounting

Podman remains unsupported. In two disposable guests, the Docker compatibility API returned an empty cache list while a second build could still read both cache mounts. A caller cannot infer zero cache use or select records for cleanup from this response.

To reproduce the [provider observation](https://github.com/FutureDevGuys/dev-tools/issues/41#issuecomment-8231418601), use an offline x86-64 Linux guest with rootful Podman 6.2.1 (`3471162e`), Buildah 1.46.0 and VFS. Both runs used Linux 6.18.71-2-lts.

1. Build from scratch with local shell and file utilities, using `--pull=never --isolation=chroot --layers=false`. In one `RUN` step mount two caches with distinct IDs and targets. Write a different marker in each and zero-filled files of 4 MiB and 8 MiB.
2. Query `podman system df -v` and the guest's local Podman service. The native CLI showed one image, no containers or volumes and no selectable cache records. The first guest received HTTP 404 at `/libpod/system/df`. In the second guest `/v6.2.1/libpod/system/df` matched the CLI inventory. The compatibility endpoint `/system/df` returned `"BuildCacheUsage":{}`. Although `/version` advertised Docker API 1.44, `/v1.51/system/df?type=build-cache` returned HTTP 200 with `"BuildCache":[]`.
3. Start a second scratch build with the same flags and cache IDs. Replace the write step with a read of both markers and lengths. Both markers matched and the files totaled 12,582,912 logical bytes. Physical reclaimable space remains unknown.

This exercise only queried the provider and ran builds. It did not run Dev Cache, test rootless Podman or prune storage.

### Acceptance matrix

| Case | Required evidence |
| --- | --- |
| Preview | Only allowed GETs; unchanged exposed cache and sentinel inventories, fixture bytes, and Dev Cache root/configuration state. |
| Local daemon | Readable, root-owned held ELF `dockerd` identity matches the native peer; locality remains stable on every connection before apply. |
| Unverified locality | Forwarding proxy, unreadable procfs executable, user-owned/non-ELF/wrong-name executable, group/world-writable ancestry (including sticky directories), or an unprovable inherited listener permits only otherwise-valid preview accounting; apply reports blocked, exits 3 with `native-daemon-locality-unverified` and issues no POST. |
| Changed attestation | Changed peer, executable identity, socket custody or locality proof stops further work; already confirmed mutations remain accurately reported. |
| Exact deletion | At least one positively eligible selected ID actually disappears; response deleted IDs contain only that request's ID; fresh post-accounting succeeds. A zero-deletion HTTP 200 does not pass. |
| Unselected isolation | Independent unselected IDs, shared-cache sentinel, exported image, containers, volumes and fixture bytes remain. |
| Wrong scope | Wrong engine ID, root or privilege domain causes no POST. Repeat with scope changing between observations. |
| Invalid selection | Omitted apply IDs, duplicate/unsafe IDs, more than 32 IDs, unknown types, active/shared records and missing/malformed required fields cause no POST. A present-but-ineligible record rejects the entire selection. |
| Already satisfied | Selected IDs absent from valid current accounting receive no POST. Repeating a successful apply completes with `changed=false` when all selected IDs are absent. |
| Post-observation truth | A reported deleted ID that remains is a scope failure retaining established change. A selected eligible record that remains produces incomplete/deferred exit 3; a newly protected record remains with its observed abstention. |
| Empty accounting | Explicit `BuildCache: null` and `[]` represent empty lists; omitted or malformed accounting fails. |
| Native race | A selected record becoming active or shared before prune is protected by native checks. Record actual protected state; a fake response is insufficient. |
| Partial results | Interrupt/fail a later request after earlier confirmed deletion; preserve confirmed progress, stop remaining requests and accurately report uncertain effects. |
| Response failure | Delayed/truncated/oversized/malformed responses and provider disconnects terminate within bounds; post-POST failures never claim known no change. |
| Cancellation | Connect/read/write stalls and Ctrl-C settle promptly within the operation deadline; delayed native responses are not prematurely cancelled by a write-half close. |
| Ambient inputs | Conflicting Docker host/context/Buildx/proxy/hook inputs do not change the explicit Unix destination or invoke another process. |
| Unsupported scope | Podman and non-Linux entrypoints report unsupported without contact; remote URLs and invalid socket custody fail closed. |

Adversarial fake-socket fixtures can establish client-side rejection, exact request encoding, framing limits and deterministic race sequencing. They cannot replace native deletion, active/shared protection, local-daemon admission or rootful/rootless acceptance. An ordinary fake socket server must fail apply's locality check; source-level mutation fixtures need an internal test seam, never a production trust override. Capture allowed-request traces, before/after inventories, product JSON and process exit results. Mark every unexecuted case NOT RUN rather than skipped-success. Retain evidence outside the disposable VM, then destroy the whole VM; do not use general engine prune as cleanup. Signed installed-artifact and clean-device product acceptance remain separate release gates.

Reclaimed-byte accumulation is checked. If it overflows, `reclaimed_bytes` is null and the operation fails while retaining every provider-confirmed deleted ID and established change.
