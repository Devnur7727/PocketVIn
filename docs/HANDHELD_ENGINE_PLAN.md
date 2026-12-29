# PocketVIn — Handheld Core Engine Optimization Plan

Target hardware:
- **Steam Deck**: Linux (SteamOS / Bazzite), Zen 2 4C/8T (single L3), RDNA 2 (`gfx10.3`), 16 GB LPDDR5 shared UMA.
- **ROG Ally Z1 Extreme**: Windows 11 or Linux (Bazzite / SteamOS), Zen 4 8C/16T (single L3), RDNA 3 (`gfx11`), 16 GB LPDDR5 shared UMA.

Base repository:
- Upstream: `WingVIn` v0.1.19 (`12f49f4577ebb15386f9021e3c7775c4697507d4`, remote `upstream`).
- Working branch: `handheld/core-engine` (keeps `main` clean on upstream base).
- Builds **both** Linux (`./install.sh`) and Windows (`.\build-windows.ps1` + `patches/windows/mesa.patch`).

Goal:
- **Zero visual downgrades** — optimize how the engine executes across **RAM/UMA, storage/streaming, CPU/TDP scheduling, GPU submission, and native RDNA 2/3 shaders**.

---

## Core Design Principle: One Cross-Platform APU Profile

Add a single small detection helper (in `crates/pengvin-core/src/gpu.rs` / `crates/pengvin-core/src/handheld.rs`):
- `is_apu()`: true when Linux `shares_ram()` is true, Vulkan reports `PhysicalDeviceType::INTEGRATED_GPU`, or Windows `adapters_windows` reports a unified/integrated adapter (plus env override for testing: `PENGVIN_HANDHELD_PROFILE=1|0`).
- `is_single_l3_low_core()`: true when `host.l3.len() == 1` and physical cores `<= 8` (covers both 4C/8T Steam Deck and 8C/16T Z1E).
- Desktop discrete GPUs keep existing behavior untouched unless explicitly opted in.

---

## Phase 1 — Unified Memory, RAM & Zero-Copy (Biggest Win on 16 GB APUs)

| File | Current State (Verified @ `12f49f4`) | Planned Change |
| --- | --- | --- |
| `crates/pengvin-vk/src/vk/host.rs:59-63` | `UNIFIED_BLOCK = 64 MiB`, `UNIFIED_LOW_WATER = 32 MiB`, `UNIFIED_SPARE = 128 MiB`, `UNIFIED_MOST_SPARE = 256 MiB` | Add `PoolPolicy::APU_UNIFIED` (`16 MiB` block, `8 MiB` low water, `32 MiB` spare, `64 MiB` max spare, `drop_spares_under_pressure = true`) selected on APUs. |
| `crates/pengvin-vk/src/vk/host.rs:108-127` | `SpillTypes::select` always picks `host_visible_uncached` before `host_visible_cached` | On unified memory, prefer `host_visible_cached` so CPU reads avoid slow uncached stalls over LPDDR5. |
| `crates/pengvin-gpu/src/pager_vram.rs:41, 66, 928-941` | `SMALL_BLOCK_RESERVE` defaults to `Nvk` only (`FEW_BLOCKS = 8` vs `SPARE_BLOCKS`) | Enable `SMALL_BLOCK_RESERVE` on APUs too, and scale `GROWTH` / `cold_pool_limit` headroom proportionally to total shared RAM. |
| `crates/pengvin-hle/src/modules/dstorage/blocks.rs:8-32` | `RESERVE = 3072 MiB`, `FILE_CACHE_FLOOR = 2048 MiB`, `DECODED_BASE = 512 MiB`; `keeps()` skips double-cache only on Windows `>6` cores & cards `>= 14 GiB` | Extend `keeps()` to skip redundant decoded double-caching on fast-SSD APUs on **both Linux and Windows**; scale `RESERVE` / `FILE_CACHE_FLOOR` to shared RAM instead of fixed 3 GiB / 2 GiB. |
| `crates/pengvin-vk/src/vk/provider.rs`, `feed.rs`, `feed/parallel.rs`, `feed/shadows.rs` | Runs multi-threaded CPU page-diffing + shadow copy store meant for PCIe discrete GPUs | Expand `NO_SHADOW` / direct-in-place handling for coherent APU pages so CPU-visible allocations skip shadow storage, `DiffJob` scans, and redundant `MOVE` migrations. |

---

## Phase 2 — CPU Threading & Shared-TDP Power Pacing (1% Lows & Wattage)

| File | Current State (Verified @ `12f49f4`) | Planned Change |
| --- | --- | --- |
| `crates/pengvin-vk/src/topology.rs:114-136` | `share_one_cache()` is `#[cfg(windows)]` and requires `LEAST = 12` logical threads (covers Z1E 16T Windows only; misses Steam Deck 8T & Linux) | Generalize to cross-platform single-L3 APU mode covering **4C/8T–8C/16T** on both Linux and Windows; avoid oversubscribing 13 workers on 4C/8T; keep one thread slot clean for submission/present. |
| `crates/pengvin-linux/src/work_pool.rs` | `MAX_THREADS = 8` (`available_parallelism() / 2`) | Cap background scan/feed pool to `2` threads on APUs (especially after direct-in-place skips most diffing). |
| `crates/pengvin-game/src/spin_fixes.rs` | `CRITICAL_SPIN_CAP = 1024` | Make cap APU-aware (`64–128` on 4C–8C shared-TDP APUs) so contended locks yield power/cycles back to iGPU and runnable threads. |
| `crates/pengvin-gpu/src/d3d12x/queue/sender.rs` | `IDLE_TICKS = 200_000`, `SHORT_TICKS = 20_000`, `LONG_TICKS = 136_000`; `PRESENT_BESIDE` is `NvidiaAndNvk` | Shorten busy-linger ticks on APUs so `pengvin-send` sleeps promptly on `futex`/`WaitOnAddress`; test `PRESENT_BESIDE` on AMD/RADV behind an env gate. |
| `crates/pengvin-vk/src/pacing.rs` | `SPIN_TAIL_NS` busy-spin tail at every frame deadline | Shrink/disable busy-spin tail on APUs when running on battery or locked 30/40 FPS cap. |
| `crates/pengvin-gpu/src/d3d12x/compiler.rs` | Background compile permits scaled by RAM | Throttle gameplay-time shader specialization permits on 4C–8C / 16 GB APUs to prevent stutter and RSS spikes; keep initial precompile eager. |

---

## Phase 3 — Pure GPU Speed (Native RDNA 2 & RDNA 3 Shaders)

| File | Current State (Verified @ `12f49f4`) | Planned Change |
| --- | --- | --- |
| `crates/pengvin-gpu/src/d3d12x/native/registry.rs` | `Rdna3` dropped from 18 → 15 after `*_FAST` cleanup; missing `Rdna3` ports for `cascade.mesh`, `vehicle.{mesh,frag}`, `s13.comp`, `probe_shadow`, `screen_probes`, `probe_gather`, `deferred_textured_alpha_clip`, `prop_foliage_deferred.mesh` | 1. Audit git/upstream rationale for removed `*_FAST` variants before touching them. 2. Port & validate missing `Rdna3` variants for ROG Ally Z1E (`gfx11`). 3. Verify occupancy/wave32 vs wave64 on 8–12 CU APU counts (`gfx10.3` & `gfx11`). |

---

## Verification & CI Strategy

- **Local Android box:** No `rustc`/`cargo` installed — edits can be staged cleanly and verified via GitHub Actions once a new GitHub remote is connected (matrix: Linux `x86_64-unknown-linux-gnu` + Windows `x86_64-pc-windows-msvc`), or built directly on a PC.
- **No blind performance claims:** Measure p50 / p95 / p99 frame times, RSS + GTT/VRAM peak, `feed` CPU time, `dstorage` cache hit/miss (`PENGVIN_STREAM_TELL`), and TDP wattage on both Steam Deck and ROG Ally Z1E.
- **Windows driver note:** Any changes to `patches/windows/mesa.patch` require rebuilding `vulkan_radeon.dll` with a fresh 40-hex `-Dradv-build-id` (see `patches/windows/README.md`).
