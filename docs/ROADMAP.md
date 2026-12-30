# PocketVIn — Complete A–Z Engineering Roadmap

**Repository:** https://github.com/Devnur7727/PocketVIn  
**Branch:** `handheld/core-engine`  
**Base:** WingVIn v0.1.19  
**Targets:** AMD Steam Deck (RDNA2) and ROG Ally Z1 Extreme (RDNA3)  
**OS targets:** SteamOS/Linux/Bazzite and Windows 11  
**Memory targets:** 16 GB first, with scaling to 24 GB and 32 GB systems

## 1. Mission and non-negotiable rules

PocketVIn aims to improve the use of AMD APU unified memory, CPU/GPU data movement, streaming, residency, synchronization, and scheduling.

1. Never reduce graphics quality to claim a performance gain. Do not lower resolution, textures, geometry, effects, shadows, filtering, or other visual settings.
2. Correctness comes before performance. Never remove a copy, barrier, wait, shadow, or mapping because it merely looks redundant.
3. Trace the full producer-to-consumer call chain, including ownership, lifetime, synchronization, and fallback paths.
4. Do not guess FPS, frame-time, power, bandwidth, or stutter improvements.
5. Separate CI/build validation from runtime correctness and hardware performance validation.
6. Keep risky or unmeasured optimizations opt-in.
7. Preserve upstream compatibility where practical and document intentional divergence.
8. Focus on AMD RDNA2/RDNA3; do not add unrelated NVIDIA work.
9. Support Linux and Windows paths independently.
10. Do not commit or push without explicit user authorization.

## 2. Existing foundation and known status

PocketVIn is based on WingVIn v0.1.19 and is not a greenfield UMA implementation.

Important existing areas:

- `crates/pengvin-vk/src/um.rs` and `um/`: virtual-memory mapping and shared CPU/GPU access.
- `crates/pengvin-vk/src/vk/feed.rs` and `vk/feed/`: CPU write tracking, dirty ranges, shadows, feed staging, and direct-feed paths.
- `crates/pengvin-vk/src/vk/provider.rs` and `vk/backing.rs`: backing and provider logic.
- `crates/pengvin-gpu/src/pager_vram.rs`: streamed geometry placement and GPU pager.
- `crates/pengvin-vk/src/residency.rs` and `vk/host.rs`: residency and host resource management.
- `crates/pengvin-hle/src/modules/dstorage/`: DirectStorage pipeline.
- `crates/pengvin-apu/src/lib.rs`: APU coordinator and related diagnostics.

Previously verified CI state (2026-12-30):

- Branch HEAD: `19a3b4d81195245b7d2fd2285bb7a8a43d4c2319`.
- Linux and Windows CI jobs passed.
- `pengvin-apu` unit tests passed.
- Modified core crate checks passed.
- GFX11 shader compile validation passed.

These results prove only the checks that ran. They do **not** prove runtime correctness, rendering correctness, or performance on a Steam Deck or ROG Ally.

Known observations and cautions:

- WingVIn already has a substantial unified-memory architecture; do not characterize it as a conventional discrete-GPU-only PCIe design.
- `reserve_direct()` / `send_direct()` may avoid an additional CPU temporary staging copy in eligible cases. Eligibility, frequency, and correctness require full call-chain proof and measurement.
- The staging ring has been identified as 64 MiB, with a 16 MiB per-batch budget. Do not enlarge it without measuring occupancy, wrap behavior, waits, and throughput.
- The parameter arena is 100 MiB, split into constants, skins, and scene-table regions. Its copy bypass and fallback must be proven before use.
- `POCKETVIN_NO_SHADOW` changes a Mesa/RADV driver flag; it does not itself remove Rust-side shadow tracking and is not proof of end-to-end zero-copy.
- The frame compiler path is not currently an active AMD optimization by default.
- The APU coordinator is opt-in; its hooks do not prove a performance improvement.
- Decoded-cache trimming has measurement/timing limitations and a possible concurrency race that must be confirmed against current source.
- RDNA3 shader coverage is incomplete in some areas. Compilation is not rendering validation.

## 3. AI agent operating instructions

Work milestone by milestone. Do not attempt a sweeping rewrite.

For every milestone:

1. Inspect the current branch and source; do not assume this document is perfectly current.
2. Identify exact files, functions, types, call sites, and tests.
3. Trace complete producer/consumer paths, including fallback paths.
4. Record current behavior and invariants before editing.
5. Separate source-proven facts from assumptions and hypotheses.
6. Propose the smallest safe change.
7. Add or update tests with the change.
8. Run formatting, targeted tests, and relevant platform/build checks.
9. Review the final diff for unintended changes and any graphics-quality reduction.
10. Update documentation and the milestone report.
11. Stop and report if hardware evidence is required but unavailable.

Each milestone report must include: objective; inspected files/functions; current behavior; evidence and call-chain trace; risks/invariants; changes made or “no code changes”; exact tests/checks and results; what those checks do not prove; open questions; and recommended next milestone.

Agent restrictions:

- Never fabricate benchmark numbers.
- Never claim zero-copy until all relevant copies and ownership transitions are accounted for.
- Never remove synchronization based on intuition.
- Never change defaults for an unmeasured optimization.
- Never reduce graphics quality.
- Avoid unrelated refactors.
- Do not commit, push, or rewrite history without explicit approval.
- If current source contradicts this roadmap, report the discrepancy and follow current source.

# 4. Complete project roadmap

## Milestone 0 — Baseline and repository integrity

**Goal:** Establish a reproducible baseline.

Tasks:
- Confirm repository, branch, base revision, and HEAD.
- Review commits since base and summarize each behavior change.
- Confirm Linux and Windows CI workflows and coverage.
- Record build/test commands, platform-specific paths, feature flags, ignored tests, and hardware-dependent tests.
- Check the branch for accidental graphics-quality changes.
- Create/update `BASELINE.md`.

Deliverables: baseline document, exact command list, commit/CI summary, and list of unverified hardware claims.

Exit criteria: every validation claim is tied to an exact command or CI run.

## Milestone 1 — Complete CPU-to-GPU byte-travel audit

**Goal:** Understand where each important byte originates, travels, is copied, becomes visible, and is consumed.

Inspect at minimum:
- `crates/pengvin-vk/src/um.rs` and `um/`
- `crates/pengvin-vk/src/vk/provider.rs`
- `crates/pengvin-vk/src/vk/backing.rs`
- `crates/pengvin-vk/src/vk/feed.rs`
- `crates/pengvin-vk/src/vk/feed/shadows.rs`
- `crates/pengvin-vk/src/vk/feed/parallel.rs`
- `crates/pengvin-vk/src/vk/feed/card.rs`
- `crates/pengvin-vk/src/residency.rs`
- `crates/pengvin-vk/src/vk/host.rs`
- `crates/pengvin-gpu/src/pager_vram.rs`
- `crates/pengvin-hle/src/modules/dstorage.rs` and `dstorage/`
- relevant D3D12 readback and Vulkan mapping code.

Trace:
1. CPU writes to title memory.
2. Dirty-page detection on Linux and Windows.
3. Dirty-range collection/coalescing.
4. Shadow creation, update, and invalidation.
5. Feed staging and direct-feed eligibility.
6. CPU temporary allocations and copies.
7. Staging-ring allocation, wrap, submission, and reuse.
8. GPU buffer copy/fill operations.
9. GPU-visible backing allocation and mapping.
10. Residency decisions and migration.
11. DirectStorage read/decompression destination.
12. Pager placement of streamed geometry.
13. Image/texture upload and layout conversion.
14. GPU-to-CPU readback and host visibility.
15. Resource lifetime, synchronization, and fallback behavior.

For every path document source/destination memory, visibility, owner, copy type/reason, synchronization, lifetime/reuse, fallback, and available/missing measurements.

Deliverables: byte-travel diagrams, copy inventory, direct-feed eligibility map, unresolved questions.

Exit criteria: every major path has producer, consumer, lifetime, synchronization, and fallback documented. No copy-removal proposal rests on an incomplete path.

## Milestone 2 — Correctness and architectural stabilization

**Goal:** Fix correctness risks before performance-policy changes.

Tasks:
- Revalidate suspected races against current source.
- Inspect `DECODED_NONEMPTY` updates and trimming in `dstorage/blocks.rs`.
- If a stale-scan race is confirmed, design a concurrency-safe update and add a regression/stress test.
- Review `Shadow::Follows` and `Shadow::Zero` transitions.
- Verify same-word and overlapping CPU/GPU write behavior.
- Verify dirty-page tracking/invalidation on both OS paths.
- Verify direct-feed fallback cannot expose stale or uninitialized data.
- Verify ownership/lifetime across asynchronous work.
- Review error and device-loss paths.
- Clarify that diagnostics may add mutex/logging overhead even if rendering policy is unchanged.

Deliverables: correctness issue register, regression tests, updated invariants.

Exit criteria: confirmed defects are fixed and tested; hypotheses remain explicitly labeled until confirmed.

## Milestone 3 — Trustworthy memory and data-movement telemetry

**Goal:** Measure before tuning.

Add or verify counters for:
- CPU-dirtied bytes and dirty-range count/size distribution.
- Bytes selected for feed, CPU-staged, GPU-copied, direct-fed, zero-filled, and skipped as unchanged.
- Staging-ring occupancy/high-water mark, wraps, allocation waits, batch sizes, and budget utilization.
- CPU time for detection, collection, shadowing, and staging.
- GPU copy/fill time where measurable.
- Pager allocation, placement, eviction, migration bytes, and waits.
- Residency transitions and wait time.
- DirectStorage compressed/decompressed bytes, decoded-cache retention, and trim results.
- Readback bytes and wait time.

Rules:
- Distinguish interval counters from cumulative counters.
- State units and semantics.
- Do not call last-trim-pass cache measurements “live occupancy”.
- Distinguish chunk payload bytes from allocator/map overhead.
- Avoid high-frequency hot-path logging.
- Make costly diagnostics opt-in and document overhead.

Deliverables: telemetry definitions/schema, diagnostics guide, repeatable log-capture instructions.

Exit criteria: counters have consistent documented meanings; counters alone are not presented as proof of performance.

## Milestone 4 — Resource ownership and unified-memory model

**Goal:** Make memory ownership explicit enough for safe policy decisions.

Tasks:
- Document title RAM, shared mappings, GPU backing, staging, shadows, pager memory, and readback memory.
- Define owner, lifetime, CPU/GPU access, and valid state transitions.
- Identify truly shared resources versus mirrored/copied resources.
- Review alignment, granularity, and mapping constraints.
- Model 16 GB constraints and scaling to 24/32 GB.
- Do not assume all physical RAM has equal CPU-read, CPU-write, and GPU-access performance.

Deliverables: UMA/resource ownership document, state/lifetime diagrams, memory-type/access table.

Exit criteria: each major resource has a documented owner, lifetime, access model, and transition rules.

## Milestone 5 — Smart UMA data movement

**Goal:** Reduce unnecessary movement without compromising correctness.

Tasks:
- Establish direct-feed eligibility and usage frequency.
- Verify every caller of `reserve_direct()` and `send_direct()`.
- Prove data remains valid until GPU consumption completes.
- Confirm dirty-range coverage and partial-page/alignment handling.
- Determine whether arena writes are fully observed by feed.
- Verify arena offsets, lengths, consumers, and lifetimes.
- Prove `POCKETVIN_DISABLE_ARENA_COPIES=1` behavior, including fallback when `written()` returns false.
- Check for stale data, missed feed ranges, duplicate transfers, and races.
- Compare direct and staged feed with byte counters and timings.
- Keep experimental bypasses opt-in until validated.

Deliverables: direct-feed correctness report, arena bypass proof or rejection, hardware measurements when available.

Exit criteria: enabled bypasses have complete correctness proof and safe fallback. No zero-copy claim without accounting for all relevant copies.

## Milestone 6 — DirectStorage and streaming pipeline

**Goal:** Improve streaming and memory-pressure behavior.

Tasks:
- Trace DirectStorage read/decompression from input through final destination.
- Identify compressed input, decoded output, temporary buffers, and destination.
- Determine when data is decoded directly into title memory.
- Trace subsequent GPU pager handling.
- Measure decoded-cache occupancy, retention, trim frequency, and reclaimed bytes.
- Review trim timing when workers are busy versus idle.
- Review `decoded_limit()` refresh cadence.
- Clarify whether accounting covers chunk payload only or broader overhead.
- Investigate concurrency around the decoded-nonempty flag.
- Measure streaming bursts, decode stalls, allocation stalls, and pager placement costs.
- Do not increase cache sizes without evidence.

Deliverables: DirectStorage byte-travel diagram, cache-accounting definitions, streaming telemetry, cache-state tests.

Exit criteria: cache policy uses trustworthy measurements and introduces no stale-data/lifetime regression.

## Milestone 7 — GPU pager and residency policy

**Goal:** Make placement decisions appropriate for AMD APUs.

Tasks:
- Trace pager allocation and placement.
- Identify resources kept in shared RAM versus moved to GPU backing.
- Trace eviction, migration, reuse, and synchronization.
- Measure allocation failures, evictions, migration bytes, and waits.
- Detect repeated migrations or location oscillation.
- Classify resources by access pattern and reuse.
- Evaluate streamed geometry placement by resource class.
- Preserve correctness under memory pressure and allocation failure.
- Do not assume GPU-local placement is always faster on an APU.

Deliverables: residency state diagram, resource-class placement table, pager telemetry and policy evaluation.

Exit criteria: placement policies have a stated reason and measurable evidence; fallbacks remain correct under pressure.

## Milestone 8 — Global unified-memory budget

**Goal:** Coordinate memory consumers instead of tuning each subsystem independently.

Tasks:
- Inventory title RAM, GPU backing, staging, shadows, decoded cache, parameter arena, and other major allocations.
- Distinguish reserved, committed, resident, and actively used memory.
- Avoid double-counting aliases/shared allocations.
- Define pressure levels and response priorities.
- Account for 16 GB handhelds and scale to 24/32 GB.
- Never respond to pressure by reducing graphics quality.
- Review coordinator inputs; identify currently unpopulated signals such as process-limit, streaming-cache, and shader-cache.
- Describe pressure duration as sampling-based if exact duration is unavailable.
- Keep experimental coordinator actions opt-in until validated.

Deliverables: global budget model, pressure policy, documented telemetry categories.

Exit criteria: subsystems do not make conflicting/double-counted budget assumptions; pressure responses preserve visual quality.

## Milestone 9 — Bandwidth-aware scheduling

**Goal:** Reduce contention and wasted APU bandwidth.

Tasks:
- Measure CPU write/read, GPU read/write, and copy-engine behavior separately where possible.
- Identify bandwidth-competing workloads.
- Review feed batching and submission cadence.
- Review overlap between DirectStorage decode and pager placement.
- Review worker count and compiler permit policy.
- Treat existing `heavy_permits_for_ram` thresholds as a starting policy, not proven optimal values.
- Measure whether a one-permit cap helps or harms each target.
- Review queue-thread spinning and scheduling.
- Avoid concurrency increases that worsen bandwidth contention, thermals, or power.
- Keep per-device profiles explicit and reversible.

Deliverables: bandwidth contention report, scheduling proposal, Deck/Ally measurement plan.

Exit criteria: scheduling changes have repeatable evidence and no correctness regression.

## Milestone 10 — Texture, image, and layout data paths

**Goal:** Improve image-related movement without reducing image quality.

Tasks:
- Trace texture upload, staging, conversion, layout transition, and consumption.
- Identify CPU conversions and temporary copies.
- Inspect upload/readback synchronization.
- Review format and alignment constraints.
- Remove conversions only when exact format semantics are preserved.
- Evaluate upload batching.
- Keep texture resolution, filtering, compression quality, and visual settings unchanged.
- Add correctness tests or image comparisons for changed paths.

Deliverables: image data-path map, format/conversion inventory, image regression coverage.

Exit criteria: no visual-quality change; every removed conversion/copy has a proven equivalent.

## Milestone 11 — Synchronization and queue efficiency

**Goal:** Reduce avoidable waiting without losing memory visibility or execution ordering.

Tasks:
- Trace every semaphore, fence, barrier, queue handoff, and host wait.
- Document producer and consumer for each synchronization point.
- Review `DirtyStages` barrier pruning in `barriers.rs`.
- Never assume a barrier is redundant from appearance alone.
- Review timeline semaphore use and staging-ring reuse.
- Review the `pengvin-send` thread and spin loops.
- Inspect `PRESENT_BESIDE` defaults and AMD behavior before changing them.
- Measure CPU/GPU waits, queue idle time, and submission overhead.
- Test stress and both OS paths where possible.

Deliverables: synchronization dependency map, barrier/wait justification table, regression tests.

Exit criteria: every altered synchronization operation has a correctness proof; no intermittent corruption or timing-sensitive regression.

## Milestone 12 — RDNA2/RDNA3 shader and GPU-path coverage

**Goal:** Complete and validate AMD GPU paths across target generations.

Tasks:
- Inventory shader variants and architecture branches.
- Audit RDNA2 and RDNA3 separately.
- Investigate missing GFX11 branches, including the `vehicle.mesh` coverage concern.
- Check paired shader compatibility, including `vehicle.frag` and `vehicle.mesh`.
- Review existing RDNA3 variants such as `irradiance_cache_shade_verify` and identify missing intended variants.
- Add compile checks for required variants.
- Add runtime rendering tests/image comparisons when hardware is available.
- Do not infer shader correctness from compilation alone.
- Do not tune shaders by lowering visual fidelity.

Deliverables: RDNA2/RDNA3 coverage matrix, compile results, hardware rendering test plan.

Exit criteria: intended target shader paths compile; runtime correctness remains explicitly unverified until hardware-tested.

## Milestone 13 — Benchmark infrastructure

**Goal:** Make hardware tests repeatable and comparable.

Tasks:
- Establish fixed workloads and repeatable game/application scenarios.
- Record game, emulator, OS, driver, firmware, device, power mode, and configuration.
- Capture frame-time distributions, not just average FPS.
- Capture 1%/0.1% lows where supported.
- Capture stutters and frame-time spikes.
- Capture CPU/GPU utilization, clocks, temperature, power, and memory pressure where available.
- Capture feed, staging, pager, residency, DirectStorage, and coordinator telemetry.
- Use warm-up and repeated trials.
- Compare baseline/candidate under identical conditions and settings.
- Record uncertainty and run-to-run variation.
- Use `PENGVIN_STREAM_TELL=1` where appropriate for streaming behavior.
- Never treat CI timings as hardware benchmarks.

Deliverables: benchmark instructions, collection scripts/configuration, baseline result format, reproducibility checklist.

Exit criteria: another tester can reproduce the procedure without hidden configuration differences.

## Milestone 14 — Automated tests and regression framework

**Goal:** Catch correctness regressions without requiring a handheld for every change.

Tasks:
- Test range tracking, alignment, dirty-range coalescing, and shadow transitions.
- Add concurrency tests for cache state and ownership transitions.
- Add property-based tests for range/allocator logic where useful.
- Test direct-feed eligibility and fallback.
- Test arena coverage and fallback.
- Test budget accounting and overflow handling.
- Test pager allocation failure and fallback.
- Add RDNA2/RDNA3 shader compile coverage.
- Maintain Linux and Windows CI.
- Separate deterministic software tests from hardware-only tests.
- Never claim software tests validate real GPU behavior when they do not.

Deliverables: expanded tests, CI coverage matrix, hardware-test checklist.

Exit criteria: critical invariants are tested and CI distinguishes compile/software checks from runtime hardware validation.

## Milestone 15 — Steam Deck and ROG Ally hardware validation

**Goal:** Verify runtime correctness and determine whether optimizations help.

This milestone cannot be completed by source inspection or CI alone.

For each device:
- Record exact model, memory configuration, OS, kernel/build, driver, firmware, and power profile.
- Establish a baseline on the reference build.
- Run identical benchmark scenarios on the candidate.
- Check for corruption, flicker, missing resources, and intermittent failures.
- Measure frame-time distributions, stutter, utilization, clocks, power, temperature, and memory behavior.
- Test long sessions, memory pressure, and streaming-heavy scenarios.
- Test suspend/resume and restart where relevant.
- Test default and each opt-in feature independently.
- Repeat runs to distinguish real changes from noise.

Deliverables: separate Deck and Ally reports, per-feature comparison table, known limitations/regressions.

Exit criteria: no performance win is claimed without repeatable hardware evidence; correctness issues are resolved; device-specific policy is supported by that device's data.

## Milestone 16 — Configuration and user experience

**Goal:** Keep stable behavior safe and experimental behavior understandable.

Tasks:
- Inventory PocketVIn environment variables and configuration.
- Document purpose, default, valid values, platform scope, risks, and interactions.
- Remove obsolete options only with compatibility consideration.
- Categorize stable, experimental, and diagnostic options.
- Keep risky optimizations opt-in until validated.
- Document diagnostic overhead.
- Provide safe fallback for unsupported hardware/drivers.
- Do not present visual-quality reductions as performance options.

Deliverables: configuration reference, safe-default policy, troubleshooting guide.

Exit criteria: users can understand/reverse experimental behavior; defaults are stable and documented.

## Milestone 17 — Final integration and upstream maintenance

**Goal:** Integrate proven work cleanly and maintain the fork.

Tasks:
- Review the full branch diff against the selected upstream base.
- Separate PocketVIn-specific changes from upstream-derived changes.
- Rebase/merge only with explicit approval and a conflict plan.
- Remove dead code and temporary diagnostics only after proving they are unused.
- Ensure docs match behavior.
- Run full Linux and Windows CI, relevant tests, and shader checks.
- Review licenses and attribution.
- Check for graphics-quality reductions and platform regressions.
- Prepare release notes separating measured results from intended benefits.

Deliverables: integration report, final CI evidence, release-note draft, upstream divergence summary.

Exit criteria: branch is coherent, buildable, tested, and documented; release material contains no unverified performance claim.

## Milestone 18 — Release readiness and maintenance

**Goal:** Ship transparently and maintain the project responsibly.

Tasks:
- Define supported hardware, OS, driver, and memory configurations.
- Publish installation and rollback instructions.
- Publish known limitations and safe defaults.
- Publish benchmark methodology and verified results only.
- Provide a bug-report template with device, OS, driver, logs, configuration, and reproduction steps.
- Track upstream changes.
- Re-run relevant audits when upstream changes memory, feed, pager, DirectStorage, shader, or synchronization code.
- Tie hardware-specific claims to tested configurations.

Deliverables: release checklist, user documentation, known-issues list, maintenance/upstream process.

Exit criteria: users can install, configure, troubleshoot, and roll back safely; all release claims are evidence-backed.

# 5. Priority order while hardware is unavailable

1. Complete the byte-travel audit.
2. Prove arena-copy bypass coverage and fallback correctness.
3. Audit `reserve_direct()` / `send_direct()` and shadow transitions.
4. Resolve confirmed concurrency and cache-accounting issues.
5. Add trustworthy telemetry for staging, feed, pager, residency, and DirectStorage.
6. Expand automated correctness tests.
7. Complete RDNA2/RDNA3 shader compile coverage.
8. Build the repeatable benchmark harness and hardware test procedure.
9. Keep runtime policy changes opt-in until hardware testing is possible.

Do not tune buffer sizes, concurrency, queue behavior, or memory thresholds based only on intuition.

# 6. Focused investigation checklists

## Arena copy bypass

Before enabling `POCKETVIN_DISABLE_ARENA_COPIES=1`, prove:
- Every arena write is visible to the feed/write-detection mechanism.
- Every region and offset is covered.
- All consumers read expected data.
- Data remains valid for the full consumer lifetime.
- `written()` returning false selects a correct fallback.
- No path skips both the arena copy and feed update.
- No path submits stale data.
- No duplicate/overlapping transfer changes semantics.
- Tests cover partial writes, boundaries, and fallback.

## Direct feed and shadows

Prove:
- Every `reserve_direct()` / `send_direct()` caller.
- Exact eligibility and rejection conditions.
- Whether each path copies or references data.
- Ownership/lifetime until GPU consumption.
- Interaction with `Shadow::Follows` and `Shadow::Zero`.
- Correctness for overlapping writes and same-word updates.
- Correctness under parallel feed and async submission.
- Fallback when direct feed is unavailable.

## Staging ring

Measure before tuning:
- Occupancy and high-water mark.
- Wrap frequency.
- Allocation wait duration.
- Batch-size distribution.
- Utilization of the 16 MiB batch budget.
- GPU completion latency before reuse.
- CPU waiting/copying time.
- Whether larger capacity reduces stalls or merely increases memory use.

## DirectStorage decoded cache

Verify:
- Cache accounting semantics.
- Trim trigger and worker-idle behavior.
- Delay between pressure change and trim.
- Reclaimed payload bytes versus total memory reclaimed.
- Concurrency of nonempty-state updates.
- Behavior while workers are active.
- Stability under streaming bursts.

## GTT write-combined memory

Treat GTT_WC as resource-specific, not a universal improvement:
- Identify exact allocations using it.
- Separate CPU-write-heavy from CPU-read-heavy resources.
- Measure CPU write throughput, readback cost, GPU access, and total frame impact.
- Verify driver/mapping semantics.
- Keep experimental policy opt-in until measured.

# 7. Definition of project success

PocketVIn succeeds when:

1. Graphics quality is preserved.
2. Memory ownership and data movement are understood and documented.
3. Shared/direct-memory paths are correct, not merely labeled zero-copy.
4. Staging, pager, residency, and streaming behavior are measurable.
5. Memory policy is safe on 16 GB devices and scales to 24/32 GB.
6. RDNA2 and RDNA3 paths have appropriate validation.
7. Linux and Windows builds/tests remain healthy.
8. Performance claims are based on repeatable Deck and Ally measurements.
9. Experimental behavior has safe fallbacks and clear configuration.
10. The project remains maintainable against upstream changes.

**Final principle:** First prove where the bytes go. Then prove the current behavior is correct. Then measure it. Only then change the policy. Never trade visual quality or correctness for an unverified performance claim.
