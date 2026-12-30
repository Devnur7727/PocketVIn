# Milestones 6 & 7 — DirectStorage Pipeline & GPU Pager/Residency Audit

> Source-verified against `handheld/core-engine` @ `19a3b4d` (with M2 `DECODED_CHUNKS` fix in working tree).

---

## Milestone 6 — DirectStorage & Streaming Pipeline

### Byte Path
1. Archive read → 8 `dstorage` workers (`crates/pengvin-hle/src/modules/dstorage.rs`).
2. `guarded_delivery()` wraps decode/landing in `catch_unwind` → turns panics into `E_FAIL` so `wait_for_lane` cannot hang (`dstorage.rs:1005-1010`).
3. Two destinations:
   - `Destination::Title` → decoded into title CPU RAM (subsequently observed by dirty-page watch + `feed.rs`).
   - `Destination::Buffer` → `hold.stamp_run_end()` → `streamed::landed()` notifies consumer *before* status write (`dstorage.rs:985-990`).
4. Caches in `dstorage/blocks.rs`:
   - `BLOCKS`: `128 MiB` cap (`format != 7` or `< 1 MiB` compressed+decoded cache).
   - `LARGE`: `14 MiB` cap (`format == 7 && file && dst.len() >= 1 MiB`).
   - `DECODED`: 8 shards × `8 MiB` chunks (`DECODED_BASE = 512 MiB`, `4 KiB..=8 MiB` entries).
5. `decoded_limit()` refreshes at `REFRESH = 1 s`; returns `0` under `POCKETVIN_UMA_COORDINATOR=1` when `defer_noncritical_work` is true.
6. **Concurrency fix (M2, C1):** replaced `DECODED_NONEMPTY: AtomicBool` with `DECODED_CHUNKS: AtomicUsize` updated under each shard's write lock (`put_decoded`, `trim_decoded`, `clear`). Zero lost wakeups between concurrent insert and trim.
7. **Accounting caveat:** `decoded_chunk_storage_{reclaimed,retained}_bytes` measures `chunks.len() * chunk_bytes` **only** (excludes `HashMap` tables, keys, allocator overhead), and `retained` is a point-in-time snapshot from the last `trim_decoded()` pass — not live occupancy.
8. **Busy-worker caveat:** `should_trim_decoded_for_coordinator()` triggers in the idle loop (`dstorage.rs:902-919`), so fully saturated workers only trim once a worker drains its queue.

**Hardware-gated:** streaming burst timing, decode-stall frequency, and optimal cache/reserve sizes on 16 GB Deck/Ally (`POCKETVIN_DSTORAGE_TUNING=1`, `PENGVIN_TEST_KEEPS`, `PENGVIN_DSTORAGE_WORKERS`).

---

## Milestone 7 — GPU Pager & Residency Policy

### Pager (`crates/pengvin-gpu/src/pager_vram.rs:1-120`)
- Moves 2 MiB blocks (`BLOCK = 2 MiB`) from Window A (RAM) → Window B (card slab, `SLAB = 64 MiB`).
- **Normal path (`place`):** GPU copies Window A → Window B in the next prologue via identity buffers (zero CPU copy).
- **CPU fallback (`copy_fenced`):** used only when GPU cannot read Window A (CPU-only, no identity buffer, driver refused) **or** while a list with a memory wait is running on the GPU (`d3d12x::queue::card_waits_running`).
- **Release safety (`unbind`):** restores RAM visibility and returns card memory only after active submissions and staged uploads complete.
- **`StockBudget`:** samples every **`50 ms` on integrated GPUs** vs `250 ms` discrete; caps stock growth using `room_for_stock()` (`gtt_total != 0 && reclaim() == 0`).
- **Switches:** `SMALL_BLOCK_RESERVE` (default `Nvk`, opt-in `POCKETVIN_SMALL_BLOCK_RESERVE=1`: 8 vs 32 spare blocks), `LINE_COPIES` (`Always`), `STREAMED_RETURNS` (`Always`), `GEOMETRY_STAYS` (`WindowsNotNvidia`, active on Z1E Windows).

### Residency (`crates/pengvin-vk/src/um.rs:4700-4765, 5215-5310`, `residency.rs`)
- `return_to_ram` only eligible when **all** hold: `page.card && !want_card && page.had_title_view && !reach.kept && !reach.readback && !reach.full && reach.marked == 0 && !urgent && !tight && ram_room > RESIDENCY_STEP && idle`.
- `reach.readback`, `reach.kept`, and `reach.tables` strictly block eviction/migration.
- `SLIM_RESERVE` (default `Nvk`, opt-in `POCKETVIN_SLIM_RESERVE=1`): `total/12` (min `512 MiB`) on `< 15 GiB`.
- `POCKETVIN_UMA_COORDINATOR=1`: triggers `trim_heap()` + `record_trim_request()` when cached decision `pressure >= High`.

**Hardware-gated:** whether GPU-local slab placement beats direct RAM reads on Deck/Ally LPDDR5, and whether `SMALL_BLOCK_RESERVE` / `SLIM_RESERVE` reduce pressure or cause refill churn.
