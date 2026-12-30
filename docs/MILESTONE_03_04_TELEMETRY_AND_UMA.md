# Milestones 3 & 4 — Telemetry Schema & Resource Ownership Model

> Source-verified against `handheld/core-engine` @ `19a3b4d` (working tree includes M2 `DECODED_CHUNKS` fix).

---

## Milestone 3 — Telemetry Schema & Gaps

Full live field definitions live in [architecture/DIAGNOSTICS.md](architecture/DIAGNOSTICS.md). Below is the roadmap gap matrix:

| Roadmap Metric | Current Status | Where / Gap |
| --- | --- | --- |
| CPU-dirtied bytes & dirty-range size histogram | **Missing** | `dirty.rs` / `feed.rs` only emit `planned_work_pages` (page count) |
| Feed bytes selected / staged / copied / skipped | **Partial** | `handled_pages`, `compared_pages`, `whole_pages`, `bytes_copied`, `copies_sent` emitted every ≥5 s (`feed.rs`) |
| Direct-fed vs fallback (`Upload::Host`) ratio | **Implemented (`4112089`)** | `direct_batches_5s`, `host_batches_5s` emitted every ≥5 s (`feed.rs`) |
| Zero-filled bytes (`vkCmdFillBuffer`) | **Partial** | `zero_shadow_entries` counts entries, not `vkCmdFillBuffer` byte total |
| Staging-ring occupancy / HWM / wraps / waits | **Implemented (`4112089`)** | `ring_hwm_mib`, `ring_in_use_mib`, `ring_wraps_total`, `wait_results_5s` (`card.rs::RingStats` + `WAIT_RESULTS` atomic; measures occupancy/reuse, **not** GPU transfer duration) |
| CPU time (scan / stage / send / shadow keep) | **Implemented** | `scan_ms`, `stage_copy_ms`, `send_ms`, `shadow_keep_ms` (`feed.rs`, opt-in `POCKETVIN_DIAGNOSTICS=1`) |
| GPU copy / fill execution time | **Missing** | Would require timestamp queries around `card.rs` transfer command buffers |
| Pager allocation / eviction / migration / waits | **Partial** | `pager_copy_fenced_mib_5s`, `pager_places_5s`, `pager_unbinds_5s` (lock-free atomics, `POCKETVIN_DIAGNOSTICS=1`); GPU prologue bytes & waits still missing |
| Residency transitions & wait time | **Partial** | `pressure_transitions_*`, `trim_requests_*`, `high_pressure_ms_*` (≥50 ms sampling), `residency_settle_calls_5s`, `residency_settle_ms_5s` |
| DirectStorage compressed / decompressed / decoded cache | **Partial** | `PENGVIN_STREAM_TELL=1` prints request stats; `decoded_payload_live_mib` tracks live populated `Vec::len()`, `decoded_allocated_live_mib` tracks live `Vec::capacity()` (fed to coordinator), and `decoded_chunk_storage_{reclaimed,retained}_mib*` track last `trim_decoded()` pass (all exclude `HashMap`/allocator metadata) |
| Readback bytes & wait time | **Partial** | `readback_linear_mib_5s` (`copy_linear_rows` payload bytes); wait duration still missing |

**Hard rules preserved:** interval vs cumulative vs gauge clearly separated; costly diagnostics remain opt-in (`POCKETVIN_DIAGNOSTICS=1`); overhead caveat documented; counters alone are not proof of performance.

---

## Milestone 4 — Resource Ownership & Unified-Memory Model

| Resource | Backing & Owner | CPU Access | GPU Access | Shared vs Mirrored | Lifetime / Reuse |
| --- | --- | --- | --- | --- | --- |
| **Title virtual RAM** | `memfd_create` (Unix) / `CreateFileMappingW` (Win) — `vk/backing.rs` | RW (title + `Seen::Ours(Mapped)`) | Identity alias via Mesa UM pool (when bound) | Shared backing, **mirrored** to arena where `feed`/`arena.rs` run | Lives while any view maps it (`OwnedFd` / `CloseHandle`) |
| **Unified GPU arena** | `VkBuffer` pieces (`arena.buffers()`) | No direct title write | RW (shaders, copies, indirect) | **Mirrored copy** of dirty title ranges | Managed by `vk/arena.rs` + `um.rs` |
| **Upload staging ring** | `64 MiB` `HOST_VISIBLE \| HOST_COHERENT \| HOST_CACHED` (preferred) — `vk/feed/card.rs:10` | W (CPU stage / `parallel_copy`) | R (`vkCmdCopyBuffer` source) | Shared CPU/GPU transfer buffer | FIFO ring guarded by timeline semaphore `self.clock` |
| **Rust `Shadows`** | Heap chunk pool — `vk/feed/shadows.rs` | RW (feed thread / parallel diff) | None | **CPU-only mirror** of last-sent page bytes | Refcounted by pool holders; updated in `pages.sent()` |
| **Parameter arena twin** | `100 MiB` (`CONSTANTS` / `SKINS` / `TABLES`) — `um/arena.rs:23-29` | W (AVX2/SSE NT streaming stores) | R (card alias) | **Mirrored copy** (bypassable opt-in) | Destroyed / reverted on `Twin::leave()` |
| **Pager slabs** | `64 MiB` resizable-BAR slabs, `2 MiB` blocks — `pager_vram.rs:56-60` | RW (fallback `copy_fenced`) | RW (Window B alias) | **Mirrored** from Window A RAM | Released only after active submissions + staged uploads finish |
| **`dstorage` decoded cache** | 8 shards × `8 MiB` chunks (`512 MiB` base) — `dstorage/blocks.rs` | RW (`RwLock` per shard) | None | CPU-only cache | Trimmed via `shrink_to(limit)`; exact chunk count tracked in `DECODED_CHUNKS` |
| **Readback targets** | Registered VA / `ConsoleLinearLayout` — `d3d12x/readback.rs` | R (after `HOST_READ_BIT`) | W (image / copy target) | Explicit GPU → CPU copy | Ordered per target address via `Lands` trait |

### Memory Capacity Scaling (16 GB → 24 GB → 32 GB)
- **Safety margins** (`pengvin-apu/src/profile.rs:116-132`): `Linux` floor `1024 MiB`, `Windows` floor `1536 MiB`, scaling `total_ram / 12` capped at `3072 MiB` (e.g., 16 GB Linux ≈ `1365 MiB`, 16 GB Windows = `1536 MiB`, 24 GB = `2048 MiB`, 32 GB = `2730 MiB`).
- **Caveat on UMA:** Not all physical RAM has uniform access speed. Write-combined GTT (`RADEON_FLAG_GTT_WC`) is fast for sequential CPU writes and slow for CPU reads; `HOST_CACHED` favors CPU diffing/reads (`card.rs:185-204`, `host.rs:122-127`).
- **Exit criterion status:** Ownership/access model documented. Runtime residency/bandwidth validation on 16/24/32 GB devices remains **BLOCKED: requires hardware**.
