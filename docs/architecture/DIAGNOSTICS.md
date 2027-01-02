# PocketVIn Diagnostics Reference

> Reference for the opt-in telemetry emitted by `POCKETVIN_DIAGNOSTICS=1`.
> Designed to keep every Steam Deck / ROG Ally Z1 Extreme benchmark analysis unambiguous: every field is classified by **window type** (interval vs cumulative vs point-in-time gauge), **units**, **source**, and **what it does NOT measure**.

---

## Enabling & Overhead

- Set `POCKETVIN_DIAGNOSTICS=1` (default: `false`, cached once via `OnceLock<bool>` in `pengvin_apu::diagnostics_enabled()`).
- Enabling diagnostics makes **zero** policy, allocation, scheduling, synchronization, or rendering changes.
- When **disabled**, `feed.rs` executes a single cached boolean check per flush, and `record_trim_request()` / `record_decoded_chunk_storage()` return immediately without locking.
- When **enabled**, `diag_record()` locks a static `Mutex<FeedDiag>` once per feed flush and emits one `tracing::info!` line when at least 5 seconds have elapsed since the previous emit (`window_ms` reports the exact elapsed duration). Overhead on real handheld hardware has **not** yet been measured; avoid attributing sub-millisecond timing differences until measured against an OFF baseline.
- `POCKETVIN_DIAGNOSTICS=1` does **not** turn on `POCKETVIN_UMA_COORDINATOR=1`. The coordinator only triggers heap trimming / decoded-cache deferral when `POCKETVIN_UMA_COORDINATOR=1` is explicitly enabled.

---

## Log Event: `pocketvin feed + coordinator diagnostics (5s interval + cumulative totals)`

Emitted from `crates/pengvin-vk/src/vk/feed.rs` (`diag_record()`).

### 1. Interval Counters (Reset Every Emit Window)

| Field | Unit | Window | Source | What It Does **NOT** Measure |
| --- | --- | --- | --- | --- |
| `window_ms` | ms | interval | `now.duration_since(since)` | Does not guarantee exactly `5000` ms — if no flush occurs, emit waits until the next flush. |
| `flushes` | count | interval | `+1` per `diag_record()` call | Not frame count; multiple flushes can occur per frame or zero while idle. |
| `planned_work_pages` | pages | interval | `planned.work.len()` | Not every page inspected on the CPU during dirty scanning (`work_into`). |
| `handled_pages` | pages | interval | `compared_pages + whole_pages` | Not guaranteed equal to pages whose bytes actually differed. |
| `compared_pages` | pages | interval | delta of `pages.counts.compared` | Not the total byte size compared if page handling skips unchanged ranges. |
| `whole_pages` | pages | interval | delta of `pages.counts.whole` | Not total whole-resource uploads outside `feed.rs`. |
| `bytes_copied` | bytes | interval | delta of `pages.counts.bytes` | **Not** total CPU↔GPU or RAM bandwidth; covers only `feed.rs` staged bytes counted in `pages.counts.bytes`. |
| `copies_sent` | count | interval | delta of `pages.counts.copies` | Not total Vulkan queue submissions across the engine. |
| `changed_shadow_entries` | entries | interval | sum of `batch.shadows.len()` | Not total bytes of shadow buffers; counts batch entries only. |
| `zero_shadow_entries` | entries | interval | sum of `batch.zero_shadows.len()` | Not driver-side `no_shadow` / `no_smem` skips inside Mesa RADV. |
| `direct_batches_5s` | batches | interval | `Upload::Ring` reservations in `feed.rs` | Not zero-copy (`parallel.rs` still copies into the mapped ring, and `vkCmdCopyBuffer` still runs). |
| `host_batches_5s` | batches | interval | `Upload::Host` fallbacks in `feed.rs` | Does not distinguish ring-full vs non-`HOST_CACHED` staging memory. |
| `wait_results_5s` | count | interval | `WAIT_RESULTS` atomic incremented on `SendResult::Wait` (survives early return) | Does not measure wait duration in ms. |
| `ring_hwm_mib` | MiB (`>> 20`) | gauge (monotonic) | `RingStats::high_water` | Peak concurrent in-use bytes across the process lifetime (never reset). |
| `ring_in_use_mib` | MiB (`>> 20`) | gauge | `RingStats::in_use` | Snapshot at emit time, not average occupancy. |
| `ring_wraps_total` | count | cumulative | `RingStats::wraps` | Times `taken()` wrapped `at` back to `0` while earlier ring slices remained in use. |
| `scan_ms` | ms (2 dp) | interval | wall time around `pages.work_into()` | Includes lock/scheduling jitter inside the `held(...)` closure, not pure CPU cycles. |
| `stage_copy_ms` | ms (2 dp) | interval | wall time around `pages.stage()` | Not GPU copy/transfer time on the command queue. |
| `send_ms` | ms (2 dp) | interval | wall time around `upload.send()` | Not GPU completion wait or presentation latency. |
| `shadow_keep_ms` | ms (2 dp) | interval | wall time around `pages.sent()` | Not Mesa-side shadow retention cost. |
| `pressure_transitions_5s` | count | interval | `coord.pressure_transitions - prev` | First emit covers process start through the first flush (`prev` starts at `0`). |
| `trim_requests_5s` | count | interval | `coord.trim_requests - prev` | Counts only coordinator-triggered trims (`coord_high`), not periodic/low-free trims. |
| `high_pressure_ms_5s` | ms | interval | `coord.high_pressure_ms - prev` | Only accumulates on `update_memory_snapshot()` ticks (`residency.rs::vram_low()`, ≥ 50 ms apart) while previous pressure was `>= High`. |
| `decoded_chunk_storage_reclaimed_mib_5s` | MiB (`>> 20`) | interval | `(coord.reclaimed - prev) >> 20` | Truncated down to whole MiB (small reclaims < 1 MiB appear as `0`). Counts `chunks.len() * chunk_bytes` only — excludes `HashMap`, keys, and allocator overhead. |
| `pager_copy_fenced_mib_5s` | MiB (`>> 20`) | interval | `ExtraDiagStats::pager_copy_fenced_bytes` delta | CPU-fallback copies inside `pager_vram.rs::copy_fenced()` only; does **not** include GPU prologue copies. Truncated down to whole MiB. |
| `pager_places_5s` | count | interval | `ExtraDiagStats::pager_place_calls` delta | Calls to `pager_vram.rs::place()`, not total bytes placed. |
| `pager_unbinds_5s` | count | interval | `ExtraDiagStats::pager_unbind_calls` delta | Actual bound blocks removed in `pager_vram.rs::let_go()` (`NotBound` excluded). |
| `readback_linear_mib_5s` | MiB (`>> 20`) | interval | `ExtraDiagStats::readback_linear_bytes` delta | Actual pixel payload copied in `readback.rs::copy_linear_rows()` (`height * row_bytes`, excluding pitch padding). Truncated down to whole MiB. |
| `residency_settle_calls_5s` | count | interval | `ExtraDiagStats::residency_settle_calls` delta | Invocations of `um.rs::settle_residency()` (including early returns). |
| `residency_settle_ms_5s` | ms (2 dp) | interval | `ExtraDiagStats::residency_settle_ns` delta | Wall-clock duration inside `um.rs::settle_residency()` (via `Drop` guard); includes scheduler jitter and `trim_heap()` time. |

### 2. Cumulative Totals (Since Process Start — Never Reset)

| Field | Unit | Window | Source | What It Does **NOT** Measure |
| --- | --- | --- | --- | --- |
| `pressure_transitions_total` | count | cumulative | `CoordinatorStats::pressure_transitions` | Sub-50 ms oscillations are suppressed by the sampling gate and hysteresis (`enter = 2`, `exit = 4`). |
| `trim_requests_total` | count | cumulative | `CoordinatorStats::trim_requests` | Not proof that `trim_heap()` actually freed card memory. |
| `high_pressure_ms_total` | ms | cumulative | `CoordinatorStats::high_pressure_ms` | Wall time between `vram_low()` samples while `prev_pressure >= High`; stays `0` on `Normal`/`Elevated` and if `vram_low()` stops being called. |
| `decoded_chunk_storage_reclaimed_mib_total` | MiB (`>> 20`) | cumulative | `CoordinatorStats::decoded_chunk_storage_reclaimed_bytes >> 20` | Does **not** measure total `dstorage` RSS, file cache, `HashMap`/key overhead, or OS allocator fragmentation. |

### 3. Point-in-Time Gauges

| Field | Unit | Window | Source | What It Does **NOT** Measure |
| --- | --- | --- | --- | --- |
| `pressure` | enum | gauge | `CoordinatorStats::pressure` (`Normal`/`Elevated`/`High`/`Critical`) | Does not imply the coordinator is actively enforcing policy unless `POCKETVIN_UMA_COORDINATOR=1`. |
| `decoded_chunk_storage_retained_mib` | MiB (`>> 20`) | gauge | `CoordinatorStats::decoded_chunk_storage_retained_bytes >> 20` | Snapshot from the **most recent `trim_decoded()` pass**, not a live continuous cache size. Counts `chunks.len() * chunk_bytes` only — excludes `HashMap`, keys, and allocator overhead. |
| `decoded_payload_live_mib` | MiB (`>> 20`) | gauge | `pengvin_apu::decoded_chunk_storage_live_bytes() >> 20` | Live populated `DecodedShard::payload_bytes` (`Vec::len()`). Useful for content stats; can underestimate reclaimable chunk capacity. |
| `decoded_allocated_live_mib` | MiB (`>> 20`) | gauge | `pengvin_apu::decoded_allocated_live_bytes() >> 20` | Live reserved `DecodedShard::allocated_bytes` (`Vec::capacity()`). Upper bound on reclaimable chunk backing; fed into `residency.rs::vram_low()`. Excludes `HashMap`, keys, and allocator metadata. |

---

## Log Event: `pocketvin windows dirty-tracking diagnostics (5s interval)`

Emitted on `#[cfg(windows)]` builds from `crates/pengvin-vk/src/vk/feed.rs` immediately after the feed + coordinator line when `POCKETVIN_DIAGNOSTICS=1`. Counters live in `crates/pengvin-linux/src/mem_windows.rs` (`mod dirty::DirtyStats`).

- **Gating:** Collection activates when `POCKETVIN_DIAGNOSTICS=1` **or** `PENGVIN_TEST_WRITE_FAULTS` is set (cached once via `OnceLock<bool>` in `dirty_stats_enabled()`). Log emission in `feed.rs` requires `POCKETVIN_DIAGNOSTICS=1`.
- **Snapshot semantics:** `dirty_stats_take()` resets each atomic field with `swap(0, Ordering::Relaxed)`. Concurrent increments are **never lost** (they land in the current or next window), but cross-field boundaries within one snapshot can straddle a concurrent update (approximate interval snapshot).

| Field | Unit | Window | Source | What It Does **NOT** Measure |
| --- | --- | --- | --- | --- |
| `veh_faults_5s` | count | interval | `DirtyStats::veh_faults` | Only matched write faults that passed writability check and `VirtualProtect`; excludes misses. |
| `veh_slots_scanned_5s` | slots | interval | `DirtyStats::veh_slots_scanned` | Total `FAST_SLOTS` entries visited across hits and misses; not CPU nanoseconds. |
| `veh_max_slots_5s` | slots | interval peak | `DirtyStats::veh_max_slots` | Worst single-fault linear scan length during the window (reset each emit). |
| `veh_misses_5s` | count | interval | `DirtyStats::veh_misses` | Scans returning `false` (no matching region, page not marked writable, or `VirtualProtect` failure). |
| `veh_unprotect_calls_5s` | count | interval | `DirtyStats::veh_unprotect_calls` | `VirtualProtect(..., PAGE_READWRITE, ...)` attempts in `on_write_fault()` (including failures). |
| `get_write_watch_calls_5s` | calls | interval | `DirtyStats::get_write_watch_calls` | Successful `GetWriteWatch` calls only (failed calls return before incrementing). |
| `get_write_watch_pages_5s` | pages | interval | `DirtyStats::get_write_watch_pages` | Page count returned by successful `GetWriteWatch` calls; not byte volume copied by `feed.rs`. |
| `bitmap_drain_pages_5s` | pages | interval | `DirtyStats::bitmap_drain_pages` | Pages appended from section-backed dirty bitmaps; excludes pages dropped on error paths. |
| `rearm_vp_calls_5s` | calls | interval | `DirtyStats::rearm_vp_calls` | Initial `VirtualProtect(..., PAGE_READONLY, ...)` attempts per contiguous run in `rearm()` (does not double-count `small_view` retries). |
| `rearm_pages_5s` | pages | interval | `DirtyStats::rearm_pages` | Pages covered by those `rearm()` attempts. |
| `drain_ms_5s` | ms (2 dp) | interval | `DirtyStats::drain_ns` | Wall time inside `written()` (includes `WATCHES` mutex wait, `GetWriteWatch`, and bitmap draining); does **not** include `rearm()` or `reset()` time. |

---

## Log Event: `pocketvin windows futex contention diagnostics (5s interval)`

Emitted on `#[cfg(windows)]` builds from `crates/pengvin-vk/src/vk/feed.rs` when **both** `POCKETVIN_DIAGNOSTICS=1` (to emit the 5 s log) **and** `PENGVIN_TEST_WAIT_COST` (strictly required to collect cycle counts and bucket metrics) are set. Counters live in `crates/pengvin-linux/src/futex_windows.rs` (`SLEPT`, `ALERTED`, `BucketStats`).

- **Gating:** `costs_counted()` checks `std::env::var_os("PENGVIN_TEST_WAIT_COST").is_some()` (cached in `LazyLock<bool>`). Plain `POCKETVIN_DIAGNOSTICS=1` alone does **not** enable `QueryThreadCycleTime` or `try_lock()` contention tracking.
- **Overhead note:** When enabled, `Bucket::lock()` calls `try_lock()` first (falling back to blocking `lock()` on `WouldBlock`) to count contention. Overhead has not been measured on ROG Ally Z1E hardware.
- **Snapshot semantics:** `wait_cost_take()` resets each atomic field with `swap(0, Ordering::Relaxed)` (no lost increments; approximate cross-field alignment).

| Field | Unit | Window | Source | What It Does **NOT** Measure |
| --- | --- | --- | --- | --- |
| `slept_calls_5s` | count | interval | `SLEPT.calls` | Calls that went down the wait path (`NtWaitForAlertByThreadId` / `WaitOnAddress`). |
| `slept_cycles_5s` | cycles | interval | `SLEPT.cycles` | Thread cycles from `QueryThreadCycleTime`, not wall-clock latency or contention across cores. |
| `alerted_calls_5s` | count | interval | `ALERTED.calls` | Calls that went down the wake/alert path. |
| `alerted_cycles_5s` | cycles | interval | `ALERTED.cycles` | Thread cycles spent alerting waiters, not waiter wake-up latency. |
| `bucket_lock_attempts_5s` | count | interval | `BucketStats::lock_attempts` | `Bucket::lock()` acquisitions across waits and wakes while `costs_counted()` is true. |
| `bucket_lock_contentions_5s` | count | interval | `BucketStats::lock_contentions` | `try_lock()` returning `WouldBlock`; does **not** measure how long the waiter blocked. |
| `bucket_max_sleepers_5s` | waiters | interval peak | `BucketStats::max_sleepers` | Peak `Vec<Sleeper>::len()` observed upon entering `Bucket::lock()`. |
| `bucket_collisions_5s` | loops | interval | `BucketStats::collisions` | `wake_bitset_at()` loop iterations where at least one sleeper in the bucket had `s.at != at` (not distinct colliding addresses). |
| `wake_loops_5s` | loops | interval | `BucketStats::wake_loops` | Total loop iterations in `wake_bitset_at()` for calls with `loops != 0`. |
| `wake_fanout_5s` | waiters | interval | `BucketStats::wake_fanout` | Total sleepers woken across `wake_bitset_at()` calls with `loops != 0`. |
| `wake_max_fanout_5s` | waiters | interval peak | `BucketStats::wake_max_fanout` | Peak sleepers woken by a single `wake_bitset_at()` call. |

---

## Log Event: `pocketvin windows unified-memory fallback diagnostics (5s interval)`

Emitted on `#[cfg(windows)]` builds from `crates/pengvin-vk/src/vk/feed.rs` when `POCKETVIN_DIAGNOSTICS=1`. Counters live in `crates/pengvin-vk/src/um.rs` (`WinUmStats`).

- **Gating:** Strictly `pengvin_apu::diagnostics_enabled()` (`POCKETVIN_DIAGNOSTICS=1`).
- **Snapshot semantics:** `win_um_stats_take()` uses per-field `swap(0, Ordering::Relaxed)` (no lost increments; approximate cross-field alignment).

| Field | Unit | Window | Source | What It Does **NOT** Measure |
| --- | --- | --- | --- | --- |
| `dense_pool_skipped_calls_5s` | calls | interval | `WinUmStats::dense_pool_skipped_calls` | Calls entering `dense_pool()` on Windows when `um::get()` is `Some` — counted **before** Unix-only eligibility checks (`shows_device_memory`, `ordered_moves()`, `dma_buf`, `ram_side_full()`), so not all would have used dense pools on Linux. |
| `dense_pool_skipped_mib_5s` | MiB (`>> 20`) | interval | `WinUmStats::dense_pool_skipped_bytes` | Requested bytes for those bypassed calls (truncated down to whole MiB). |
| `dense_heap_skipped_calls_5s` | calls | interval | `WinUmStats::dense_heap_skipped_calls` | `pool_leaving()` calls on Windows where `dense == true`. |
| `dense_heap_skipped_mib_5s` | MiB (`>> 20`) | interval | `WinUmStats::dense_heap_skipped_bytes` | Requested bytes for those bypassed `dense_heap()` calls (truncated down to whole MiB). |
| `plain_pool_skipped_calls_5s` | calls | interval | `WinUmStats::plain_pool_skipped_calls` | Windows calls to `plain_pool()` (always returns `None`). |
| `plain_pool_skipped_mib_5s` | MiB (`>> 20`) | interval | `WinUmStats::plain_pool_skipped_bytes` | Requested bytes for those bypassed `plain_pool()` calls (truncated down to whole MiB). |
| `pool_whole_reveals_flushed_5s` | calls | interval | `WinUmStats::pool_whole_reveals_flushed` | `flush_pending_reveals()` invocations from `pool_whole()` when `any_lent \|\| shown_any` is true. |
| `pool_whole_reveal_ms_5s` | ms (2 dp) | interval | `WinUmStats::pool_whole_reveal_ns` | Wall-clock duration inside those `flush_pending_reveals()` calls; excludes subsequent `placed::asked()` work. |

---

## Known Sampling & Accounting Limitations

1. **Snapshot inputs in `residency.rs::vram_low()`:** Populates `physical_total`, `host_available`, `process_limit_remaining` (`pengvin_linux::mem::before_limit()` — Linux cgroup v2 remaining limit; Windows stub always returns `None`), `gpu_heap_budget`, `gpu_heap_usage`, and `streaming_cache_bytes` (live allocated chunk capacity `decoded_allocated_live_bytes()`, upper bound on reclaimable chunk backing — excludes `HashMap`, keys, and allocator metadata). `shader_cache_bytes` remains `0` (`Default`).
2. **`ProfileMode::Off` vs tight memory:** In `pengvin-apu/src/memory.rs::MemoryCoordinator::evaluate()`, `raw` pressure classification still runs when `profile.is_tight_memory()` is true (e.g., 16 GB devices) even under `ProfileMode::Off`. This does not alter runtime behavior unless `POCKETVIN_UMA_COORDINATOR=1` is set.
3. **MiB truncation in logs:** Fields ending in `_mib` use `bytes >> 20`. Internally, `CoordinatorStats`, `WinUmStats`, and `ExtraDiagStats` retain exact `u64` byte counts.
4. **Driver-side vs Rust-side shadow tracking:** `changed_shadow_entries` and `zero_shadow_entries` observe Rust-side `feed/` shadow tracking only. Enabling `POCKETVIN_NO_SHADOW=1` changes the Mesa flag (`no_smem`) without removing Rust-side shadow tracking.
5. **`trim_decoded()` trigger condition (`dstorage.rs` / `blocks.rs`):** Baseline (`POCKETVIN_UMA_COORDINATOR` off) still trims only when a worker is idle, `idle.check` fires, **and** `available <= blocks::reserve_bytes()`. When `POCKETVIN_UMA_COORDINATOR=1` is enabled and `defer_noncritical_work` is active while decoded chunk storage is non-empty, idle workers also trigger `trim_decoded()` once via `should_trim_decoded_for_coordinator()` (clears automatically once shards drain). Busy workers still wait until they become idle.
6. **Windows telemetry unit tests vs runtime validation:** Windows CI tests (`mem::dirty::dirty_stats_tests`, `futex::tests`) validate the snapshot/reset counter logic only — **not** the underlying VEH, `GetWriteWatch`, futex wait/wake, or UM allocation behavior.
7. **No real hardware baseline yet:** All counters are unit-tested and CI-verified on Linux and Windows, but have not yet been collected on a real Steam Deck or ROG Ally Z1 Extreme. On Windows, collect the full set including futex metrics with `POCKETVIN_DIAGNOSTICS=1 PENGVIN_TEST_WAIT_COST=1`.

---

## Related Docs

- [MEMORY_AND_FEED.md](MEMORY_AND_FEED.md) — `um.rs`, `feed/*`, `residency.rs`, and `no_shadow` architecture.
- [STREAMING_AND_DSTORAGE.md](STREAMING_AND_DSTORAGE.md) — `dstorage/blocks.rs` decoded cache internals and `PENGVIN_STREAM_TELL`.
- [`../../docs/HANDHELD_BENCHMARK_GUIDE.md`](../HANDHELD_BENCHMARK_GUIDE.md) — how to run single-flag A/B sweeps on Steam Deck / ROG Ally Z1E.
