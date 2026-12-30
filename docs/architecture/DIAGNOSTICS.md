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

## Known Sampling & Accounting Limitations

1. **Snapshot inputs in `residency.rs::vram_low()`:** Populates `physical_total`, `host_available`, `process_limit_remaining` (`pengvin_linux::mem::before_limit()` — Linux cgroup v2 remaining limit; Windows stub always returns `None`), `gpu_heap_budget`, `gpu_heap_usage`, and `streaming_cache_bytes` (live allocated chunk capacity `decoded_allocated_live_bytes()`, upper bound on reclaimable chunk backing — excludes `HashMap`, keys, and allocator metadata). `shader_cache_bytes` remains `0` (`Default`).
2. **`ProfileMode::Off` vs tight memory:** In `pengvin-apu/src/memory.rs::MemoryCoordinator::evaluate()`, `raw` pressure classification still runs when `profile.is_tight_memory()` is true (e.g., 16 GB devices) even under `ProfileMode::Off`. This does not alter runtime behavior unless `POCKETVIN_UMA_COORDINATOR=1` is set.
3. **MiB truncation in logs:** Fields ending in `_mib` use `bytes >> 20`. Internally, `CoordinatorStats` retains exact `u64` byte counts.
4. **Driver-side vs Rust-side shadow tracking:** `changed_shadow_entries` and `zero_shadow_entries` observe Rust-side `feed/` shadow tracking only. Enabling `POCKETVIN_NO_SHADOW=1` changes the Mesa flag (`no_smem`) without removing Rust-side shadow tracking.
5. **`trim_decoded()` trigger condition (`dstorage.rs` / `blocks.rs`):** Baseline (`POCKETVIN_UMA_COORDINATOR` off) still trims only when a worker is idle, `idle.check` fires, **and** `available <= blocks::reserve_bytes()`. When `POCKETVIN_UMA_COORDINATOR=1` is enabled and `defer_noncritical_work` is active while decoded chunk storage is non-empty, idle workers also trigger `trim_decoded()` once via `should_trim_decoded_for_coordinator()` (clears automatically once shards drain). Busy workers still wait until they become idle.
6. **No real hardware baseline yet:** All counters are unit-tested (`pengvin-apu`) and CI-verified on Linux and Windows, but have not yet been collected on a real Steam Deck or ROG Ally Z1 Extreme.

---

## Related Docs

- [MEMORY_AND_FEED.md](MEMORY_AND_FEED.md) — `um.rs`, `feed/*`, `residency.rs`, and `no_shadow` architecture.
- [STREAMING_AND_DSTORAGE.md](STREAMING_AND_DSTORAGE.md) — `dstorage/blocks.rs` decoded cache internals and `PENGVIN_STREAM_TELL`.
- [`../../docs/HANDHELD_BENCHMARK_GUIDE.md`](../HANDHELD_BENCHMARK_GUIDE.md) — how to run single-flag A/B sweeps on Steam Deck / ROG Ally Z1E.
