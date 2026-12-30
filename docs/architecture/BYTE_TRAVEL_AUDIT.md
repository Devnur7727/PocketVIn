# Milestone 1 — Complete CPU-to-GPU Byte-Travel Audit

> Read-only source audit of `handheld/core-engine` @ `19a3b4d` (with exact file and line citations).
> **No copy, barrier, shadow, or mapping was removed.** Every hop records producer, consumer, backing/visibility, copy type, synchronization, lifetime/reuse, fallback, and measurement status.

---

## End-to-End Byte-Travel Diagram

```mermaid
flowchart TD
    Disk["Archive Files / NVMe"] --> DS["dstorage.rs<br/>read + decode (8 workers)<br/>BLOCKS (128 MiB) / LARGE (14 MiB) / DECODED (8 shards)"]
    DS -->|"Destination::Title"| Title["Title CPU RAM<br/>(backing.rs: memfd / CreateFileMappingW)"]
    DS -->|"Destination::Buffer"| Pager["pager_vram.rs<br/>2 MiB blocks, 64 MiB slabs<br/>Window A (RAM) -> Window B (card slab)"]

    Title --> Watch["Dirty-Page Watch<br/>Linux: userfaultfd / PAGEMAP_SCAN<br/>Win: MEM_WRITE_WATCH"]
    Watch --> Feed["vk/feed.rs: work_into() + stage()<br/>AVX2 parallel diff vs Rust Shadows"]
    Feed -->|"Zero run >= 64 KiB"| Fill["vkCmdFillBuffer (card.rs:418)"]
    Feed -->|"Direct ring (host_cached)"| Ring["64 MiB Staging Ring (16 MiB budget)<br/>parallel.rs -> direct_dst"]
    Feed -->|"Fallback (Upload::Host)"| HostVec["Host Vec -> parallel_copy -> Ring"]
    HostVec --> Ring
    Ring -->|"vkCmdCopyBuffer (card.rs:432)"| Arena["Unified GPU Arena<br/>(VkBuffer pieces)"]

    Title -->|"100 MiB param arena (um/arena.rs)"| NT["AVX2/SSE NT streaming stores<br/>256 x 16 KiB StripeLocks"]
    NT --> CardParam["Card Twin (CONSTANTS / SKINS / SCENE_TABLES)"]

    GPU["GPU Outputs / Targets"] -->|"VkCopyDeviceMemoryInfo / ImageCopy<br/>(d3d12x/readback.rs)"| Readback["Registered VA / ConsoleLinearLayout"]
    GPU -.->|"NOT copied back by feed.rs (feed.rs:1-4)"| Title
```

---

## All 15 Audited Paths

| # | Path | Producer → Consumer | Source → Destination Memory | Copy Type / Reason | Synchronization & Lifetime | Fallback | Measured Today? |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | **CPU writes to title memory** (`um.rs`, `vk/backing.rs:18-105`) | Title threads → RAM backing | Anonymous `memfd_create` (Unix) or `CreateFileMappingW`/large-page section (Win) | Direct CPU writes; `Seen::Ours(Mapped)` maps whole backing separately above low 4 GiB on Win | Backing stays alive while any view maps it (`OwnedFd` / `CloseHandle` on Drop) | `MapViewOfFile` fallback if `MapViewOfFile3` unavailable | Partial (`POCKETVIN_DIAGNOSTICS` sees feed output, not raw title writes) |
| 2 | **Dirty-page detection** (`pengvin-linux/src/mem/dirty.rs:56-66`, `vk/feed/watch.rs`) | Title CPU writes → dirty set | Metadata only (no byte copy) | Linux: `userfaultfd` + `PAGEMAP_SCAN`; Win: `MEM_WRITE_WATCH` | Must run before `work_into()`; refuses card pages / incompatible `uffd` | Refuses/reports error if watch unavailable | Missing raw dirtied-byte & range-size histogram |
| 3 | **Dirty-range collection/coalescing** (`vk/feed.rs`, `work_into()`) | Dirty set → `planned.work` | Metadata only | Groups contiguous dirty 4 KiB pages; coalesces zero runs `>= MIN_ZERO_FILL` (`64 KiB`, cap `256 MiB`, `feed.rs:109-111`) | Held under feed `held(...)` closure | Single zero pages stay on `vkCmdCopyBuffer` path | Partial (`planned_work_pages`, `scan_ms`) |
| 4 | **Rust shadow creation, update, invalidation** (`vk/feed/shadows.rs`, `feed.rs:3675`) | Last-sent staging bytes → `Shadows` | Heap chunk pool indexed by `(pool, offset)` + holder refcounts + `insert_zero` | **CPU RAM copy** so word-level diff avoids overwriting concurrent GPU writes (counters/pointers) in untouched words on same 4 KiB page (`feed.rs:1-4`) | Updated in `pages.sent()` *after* `upload.send()`; `MAX_PAGE_RUNS = 16` (`FEED_EXACT` raises to `PAGE/8`) | `FEED_WRITTEN_PAGES` sends whole page (probe only) | Partial (`changed_shadow_entries`, `zero_shadow_entries`, `shadow_keep_ms`) |
| 5 | **Feed staging & direct-feed eligibility** (`vk/feed.rs:316-338, 854-909, 3623-3636`, `vk/feed/card.rs:483-529`) | `Pages::stage` → `Upload::Ring` or `Upload::Host` | Eligible iff `self.host_cached && self.clock != NULL && !self.mapped.is_null()` AND `ring.room_up_to(want, PAGE)` succeeds | `Upload::Ring` writes `WorkerDiffOut` chunks into mapped `HOST_CACHED` ring directly (skips `host` `Vec` bounce + `parallel_copy`). **Still 2 copies** (page → `out.bytes` → ring, then GPU `vkCmdCopyBuffer`) | `direct_cursor.fetch_add` gives disjoint 64B-aligned slices; `self.clock` timeline sem guards reuse | `Ok(None)` → `Upload::Host` → `room()` → `parallel_copy` → `send_direct()` | Implemented (`direct_batches_5s`, `host_batches_5s` under `POCKETVIN_DIAGNOSTICS=1`) |
| 6 | **CPU temporary allocations & copies** (`vk/feed/parallel.rs:46-240`) | `title` page → `WorkerDiffOut::page_buf` (4 KiB) + `out.bytes` (256 KiB cap) | Per-worker thread-local scratch | AVX2 diff + snapshot; copies changed runs into `out.bytes`, then 64B-aligned chunks into `direct_dst` | `dispatch_lock` serializes resize; workers claim disjoint `STEAL_CHUNK = 32` ranges | Non-x86_64/non-AVX2 path uses scalar path | Partial (`stage_copy_ms`) |
| 7 | **Staging-ring allocation, wrap, submit, reuse** (`vk/feed/card.rs:10-125, 251-277, 483-565`) | `VkCopies` → GPU copy queue | `STAGING = 64 MiB` (`BUDGET = 16 MiB/batch`), `HOST_VISIBLE \| HOST_COHERENT \| HOST_CACHED` preferred (non-`DEVICE_LOCAL`) | FIFO wrap ring (`Ring::used` tracks `(signal, start, end)`); `settle(reached)` pops completed timeline values | Timeline semaphore `self.clock` + `waits` (`bind`, lanes, prior copy); resets `head = 0` when empty | `SendResult::Wait(sem, val)` when full on `Upload::Host` path | Implemented (`ring_hwm_mib`, `ring_in_use_mib`, `ring_wraps_total`, `wait_results_5s`; occupancy/reuse only, not GPU transfer duration) |
| 8 | **GPU buffer copy / fill** (`vk/feed/card.rs:418-438`) | Staging ring → unified arena | `self.staging` → `arena.buffers()` (`vkCmdCopyBuffer`) or `vkCmdFillBuffer(0)` | Transfer command buffer (one-time submit) | Ordered by `self.clock` + lane wait semaphores | Single zero pages skip `vkCmdFillBuffer` (prevents scattered RADV SDMA fills) | Partial (`bytes_copied`, `copies_sent`, `send_ms`) |
| 9 | **GPU-visible backing & mapping** (`vk/backing.rs`, `vk/provider.rs:516-527`, `patches/mesa.patch:8758, 14774`) | `um` → Mesa RADV | Placeholder 4 KiB `GTT \| GTT_WC \| NO_INTERPROCESS_SHARING` BO at `mem->identity_base`; real pool/device mem bound via `VK_UNIFIED_MEMORY_BIND_*` | `Shadow::Follows` (normal) vs `Shadow::Zero` (`alias->no_smem`, meaning *"the shadow of the range reads zero"*) | Two ioctls (addr, shadow) under `va_stripes[0..63]` | `POCKETVIN_NO_SHADOW=1` forces `NO_SHADOW_BIT` only in Mesa (**does NOT disable Rust `feed/` shadows**) | Missing Mesa-side shadow/migration counters |
| 10 | **Residency decisions & migration** (`um.rs:4700-4765, 5215-5310`, `residency.rs`) | `settle_residency` → card/RAM | `GRAIN` pages moved between RAM and card memory | Blocked when `reach.readback`, `reach.kept`, `reach.tables`, `reach.full`, or `reach.marked != 0` | `trim_card()` + `settle_residency()` coordinate with GPU activity ticks and `STREAMED_ROOM` | `POCKETVIN_UMA_COORDINATOR=1` adds opt-in `coord_high` trim request; default OFF | Partial (`trim_requests_*`, `high_pressure_ms_*`); missing pause duration & bytes migrated |
| 11 | **DirectStorage read / decompression destination** (`dstorage.rs:900-1010`, `dstorage/blocks.rs`) | Archive files → `Destination::Title` or `Destination::Buffer` | `BLOCKS` (128 MiB), `LARGE` (14 MiB), `DECODED` (8 shards x `DECODED_CHUNK = 8 MiB`, base cap `512 MiB`) | Reads/decompresses via 8 workers; caches decoded chunks if eligible (`4 KiB..=8 MiB`); `streamed::landed()` notifies consumer before status write | `RwLock` per shard; `guarded_delivery` catches panics and reports `E_FAIL` so `wait_for_lane` never hangs | `DECODED_LIMIT = 0` stops caching; `should_trim_decoded_for_coordinator()` evicts on idle worker | Partial (`PENGVIN_STREAM_TELL=1`, `decoded_chunk_storage_*` MiB) |
| 12 | **Pager placement of streamed geometry** (`pager_vram.rs:1-120`) | `dstorage` → Window A (RAM) → Window B (card slab) | `2 MiB` blocks inside `64 MiB` resizable-BAR CPU-mapped slabs | GPU copy at next prologue (`place` copies A → B via identity buffers); CPU `copy_fenced` if GPU cannot read A or while card-wait list is running | `unbind` returns memory only after active submissions + staged uploads finish | `StockBudget` (50 ms integrated / 250 ms discrete); falls back to RAM on pressure | Missing pager eviction/migration/wait counters |
| 13 | **Image / texture upload & layout conversion** (`d3d12x/sync.rs:2161-2305`, `d3d12x/textures`) | Title memory / pending queue → Vulkan images | `RetileJob` + compaction jobs recorded in `sync.rs` | `time_retiles()` / `record_compactions()`; `descriptors/handle_views/` serves `zero_view` fallback | `RetileHold` pins resources until GPU completes | `sweep_unmapped` reclaims unmapped images under budget | Missing unified texture upload byte counter |
| 14 | **GPU → CPU readback & host visibility** (`d3d12x/readback.rs:1-70`) | GPU image / device memory → title VA | `VkCopyDeviceMemoryInfo` / `VkDeviceMemoryImageCopy` + `HOST_READ_BIT` / `HOST_BIT` | Copies `ConsoleLinearLayout` rows or `ValueSpan`s out to title VA; **separate from `feed.rs`** | `Lands` trait orders per-target-address copies | None (`feed.rs` explicitly never copies GPU writes back to RAM) | Missing readback byte/wait counter |
| 15 | **Direct parameter arena copies** (`um/arena.rs:23-81, 212-295, 348-415`) | Title RAM → `CARD` twin pointer | `100 MiB`: `CONSTANTS` (`0..43.5`), `SKINS` (`43.5..84.5`), `TABLES` (`84.5..100`) | AVX2/SSE non-temporal streaming stores (`_mm256_stream_si256` / `_mm_stream_si128`) under 256 x `16 KiB` `StripeLock`s | `fence(SeqCst)` / `_mm_sfence()`; `Twin::turn()` can restore identity mapping | `POCKETVIN_DISABLE_ARENA_COPIES=1` keeps `AT == 0` → `written()` returns `false` → `rescan_cpu_writes` / `writeback` fall back to `invalidate_feed` / `announce` (`um.rs:2559-2573`) | Missing direct toggle A/B hardware data |

---

## Unresolved Questions (Require Runtime / Hardware Measurement)
1. How often does `reserve_direct()` succeed vs fall back to `Upload::Host` on Steam Deck & ROG Ally Z1E?
2. What is the peak occupancy, wrap frequency, and `SendResult::Wait` count of the `64 MiB` staging ring in streaming-heavy scenes?
3. What fraction of frame time is spent in `feed` (`scan_ms` / `stage_copy_ms` / `shadow_keep_ms`) vs `um/arena.rs` vs `pager_vram.rs` vs `d3d12x/list/commands.rs`?
4. Does Mesa's `RADEON_FLAG_GTT_WC` on placeholder/unified BOs ever hurt CPU-read patterns on real Deck/Ally LPDDR5?
