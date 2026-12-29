# Streaming, DirectStorage HLE, Pool Sizes & Mips

---

## 1. DirectStorage HLE (`crates/pengvin-hle/src/modules/dstorage.rs` + submodules)

`dstorage.rs` (3,013 lines) keeps completions strictly in queue order and uses **`const WORKERS: usize = 8;`** (`dstorage.rs:39`, `WORKER_NICE = 10` for burst workers; worker 0 stays at default nice).

Submodules (`crates/pengvin-hle/src/modules/dstorage/`):
- `ahead.rs` (553 lines): sequential read-ahead of what the last save load read.
- `archives.rs` (244 lines): archive chunk/range bookkeeping & error explanations.
- `blocks.rs` (551 lines): two-level unpacked-block cache (`DECODED_SHARDS = 8`, `DECODED_CHUNK = 8 MiB`, `DECODED_BASE = 512 MiB`) and memory reserve floors.
  - **PocketVIn update:** replaced fixed `RESERVE = 3072 MiB` / `FILE_CACHE_FLOOR = 2048 MiB` with `reserve_bytes()` / `file_cache_floor_bytes()` via `pengvin_apu::memory`.
  - `keeps(which)` bitmask (overridable via `PENGVIN_TEST_KEEPS=<sum>`):
    - `1`: packed block + unpacked bytes
    - `2`: unpacked requests
    - `4`: grow unpacked requests while a small card (`< 14 GiB`) is short of memory
    - `8`: same growth on any card
    - **PocketVIn update:** APUs (both Linux and Windows, including 4C Steam Deck) default to **`4`** instead of `15` (avoids double-caching RAM/CPU burn).
- `store.rs` (843 lines): decoded store queue (`PRESSURE_BYTES` when `available <= blocks::reserve_bytes()`).
- `disk.rs` (187 lines), `landings.rs` (213 lines), `destinations.rs` (126 lines), `pager_allocations.rs` (373 lines), `rereads.rs` (209 lines), `title_reads.rs` (61 lines), `paint.rs` (43 lines).

### Telemetry
Set **`PENGVIN_STREAM_TELL=1`** to log every 5 seconds:
- Request count, parked count, average/max wait µs, average/max run µs, `blocks::TOLD` hit/miss counters, and current simulation frame.

---

## 2. Title Heap & Pool Sizing (`crates/pengvin-game/src/pool_sizes.rs`)

- Series S Pool 2: `0x4FD0_0000` (~1,277 MiB) + transient pages `0x1290` frames.
- Series X Pool 2: `0x8970_0000` (~2,199 MiB) + transient pages `0x2C60` frames.
- `experiments.slot2_demand` (`apps/pengvin/src/settings/experiments.rs:216–226`):
  - Replaces Pool 2's built-in 32-bit allocator with a 64-bit demand-committed chunk allocator (`64 MiB` chunks).
  - **Already auto-enabled** on integrated GPUs, Windows, and cards `<= 17 GiB`.
- `start_heaps_on_demand` (`crates/pengvin-hle/src/start_heaps.rs`):
  - Commits the title's three start heaps in `2 MiB` pieces on first allocation (saves up to ~815 MiB unused driver memory). Enabled on APUs by PocketVIn.

---

## 3. Texture Mip Streaming (`crates/pengvin-game/src/mips/`)

17 files managing texture residency, mip-level holding, ahead-prefetching, and per-frame change pacing:
- `residency.rs` (833 lines) — slot residency & drop clamps
- `readers.rs` (709 lines) — reader tracking
- `loaded.rs` (491 lines) — loaded mip records
- `fake.rs` (420 lines), `views.rs` (400 lines), `readback.rs` (210 lines), `hold.rs` (209 lines), `ahead.rs` (144 lines), `lod_scale.rs` (128 lines), `pace.rs` (107 lines), `imposters.rs` (39 lines), plus 6 unit test files.

**Verified behavior (`mips/pace.rs`, `mips/hold.rs`):** Both are already adaptive — `Pace` measures real nanosecond cost per texture change and clamps per-tick quota dynamically; `Hold` tracks a 60 s half-life surge window (`SURGE_HALVES = 60.0`) and releases older held mips proportionally to `pressure`. No blind tweak needed.

---

## 4. Built-In Benchmark & Profiling Harness

- `apps/pengvin/src/benchmark/{cli,export,matrix,mod,provenance,stats,tuning}.rs` — repeatable route + A/B matrix runner.
- `crates/pengvin-profile/src/` — built-in profiler (`format`, `names`, `record`, `read`, `schema`, `symbols`, `unwind`).
- Usage checklist: [`../HANDHELD_BENCHMARK_GUIDE.md`](../HANDHELD_BENCHMARK_GUIDE.md).
