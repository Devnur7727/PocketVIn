# PocketVIn Configuration & Environment Variable Reference (Milestone 16)

> Source-verified directly from `crates/pengvin-apu/src/{lib,profile,cpu}.rs`.
> **Safe-default policy:** Under default `POCKETVIN_PROFILE=auto`, **all** experimental tuning switches remain **OFF** (exact upstream WingVIn v0.1.22 behavior). No option lowers graphics quality.

## 1. Profile & Diagnostics
| Variable | Default | Valid Values | Category | Effect & Risk |
| --- | --- | --- | --- | --- |
| `POCKETVIN_PROFILE` | `auto` | `auto`, `deck` (`rdna2`), `z1e` (`ally`/`rdna3`), `off` (`0`/`false`/`desktop`) | Stable selector | `auto` keeps experimental tweaks OFF. `deck`/`z1e` enable the **bundle-safe** subset below (excludes high-risk switches). `off` disables APU/tight-memory pressure classification even on `<= 20 GiB` RAM. |
| `POCKETVIN_DIAGNOSTICS` | `false` | `1/true/on/yes` vs `0/false/off/no` | Diagnostic | Opt-in 5 s aggregated `feed` + coordinator summary log (`docs/architecture/DIAGNOSTICS.md`). Zero policy changes; locks a `Mutex` per feed flush when ON (overhead unmeasured). |

## 2. Bundle-Safe Opt-In Flags (`OFF` under `auto`; `ON` under `deck`/`z1e`; individually overridable)
| Variable | Target File | Effect | Risk |
| --- | --- | --- | --- |
| `POCKETVIN_APU_UNIFIED_POOLS` | `vk/host.rs` | Uses `PoolPolicy::APU_UNIFIED` (`16 MiB` blocks) instead of `UNIFIED` | Unmeasured allocation/refill trade-off |
| `POCKETVIN_SMALL_BLOCK_RESERVE` | `pager_vram.rs` | Keeps 8 spare 2 MiB blocks instead of 32 | May increase slab refill pressure |
| `POCKETVIN_SLIM_RESERVE` | `residency.rs` | `total/12` (min `512 MiB`) reserve on `< 15 GiB` | Originally `Nvk` workaround; unmeasured on RADV |
| `POCKETVIN_START_HEAPS_ON_DEMAND` | `start_heaps.rs` | 2 MiB demand-commit for 3 start heaps | May cause first-touch faults / spikes |
| `POCKETVIN_DSTORAGE_TUNING` | `dstorage/blocks.rs` | RAM-scaled `dstorage` reserve/floor + `keeps=4` | May increase re-reads / decompression |
| `POCKETVIN_TOPOLOGY_SHARE_CACHE` | `topology.rs` | Single-L3 `share_one_cache` on `< 12T` / Linux | Verify actual cache topology on non-Deck/Z1E CPUs |
| `POCKETVIN_WORK_POOL_TUNING` | `work_pool.rs` | Caps `work_pool` workers (`1` on 4C, `2` on 8C) | May starve feed/scan bursts |
| `POCKETVIN_SPIN_TUNING` | `spin_fixes.rs` | Lowers `CRITICAL_SPIN_CAP` `1024 → 96` | May increase wake-up latency jitter |
| `POCKETVIN_CRITICAL_SPIN_CAP` | `spin_fixes.rs` | Explicit numeric override for spin cap | Same as above |
| `POCKETVIN_SENDER_TUNING` | `queue/sender.rs` | Shortens `pengvin-send` linger ticks | Changes submit batching / latency |
| `POCKETVIN_PACING_TUNING` | `pacing.rs` | Lowers busy-spin tail `150 µs → 35 µs` | Frame-pacing vs TDP trade-off |
| `POCKETVIN_SPIN_TAIL_NS` | `pacing.rs` | Explicit nanosecond override for spin tail | Same as above |
| `POCKETVIN_COMPILER_PERMIT_CAP` | `compiler.rs` | Caps `heavy_permits()` to `1` during gameplay | May delay shader compilation |

## 3. Always-Opt-In Flags (`OFF` even under `deck`/`z1e` bundles)
| Variable | Default | Target File | Effect & Risk |
| --- | --- | --- | --- |
| `POCKETVIN_UMA_COORDINATOR` | `false` | `residency.rs`, `um.rs`, `dstorage/{blocks,rs}` | Activates coordinator `High`-pressure `trim_heap()` + `decoded_limit() = 0` + immediate idle-worker `trim_decoded()` (M2 `DECODED_CHUNKS` fix). Unmeasured on hardware. |
| `POCKETVIN_HOST_CACHED_SPILL` | `false` | `vk/host.rs:123` | Prefers `HOST_CACHED` over write-combined spill memory. Unmeasured CPU/GPU coherence trade-off. |
| `POCKETVIN_NO_SHADOW` | `false` | `vk/provider.rs:522` | **High risk:** forces Mesa `NO_SHADOW_BIT` (`alias->no_smem` = *"shadow reads zero"*). Does **NOT** disable Rust `feed/` shadows. |
| `POCKETVIN_DISABLE_ARENA_COPIES` | `false` | `um/arena.rs:78` | Skips 100 MiB NT streaming-store copies (`written()` returns `false` → falls back to `feed`). Source-proven safe fallback; unmeasured perf. |
| `POCKETVIN_PRESENT_BESIDE` | unset (uses `PRESENT_BESIDE` switch) | `queue/sender.rs:106` | Forces `PRESENT_BESIDE` `1` or `0` on AMD/RADV. Unmeasured on Deck/Ally. |
| `POCKETVIN_DSTORAGE_WORKER_NICE` | unset (stock `10`) | `dstorage.rs` | Overrides `dstorage` worker nice (`-15..=19`). Stock `10` maps to `THREAD_PRIORITY_LOWEST` on Windows; try `0` for A/B decode-latency tests. |
| `POCKETVIN_DSTORAGE_WHILE_DRAWING` | unset (stock `2`) | `dstorage.rs` | Overrides packed decode concurrency while drawing (`1..=8`). Try `4` on 6C/8C handhelds for A/B tests. |
| `POCKETVIN_DSTORAGE_SIX_CORES` | unset (stock `4`) | `dstorage.rs` | Overrides 6-core `dstorage` ramping decode cap (`1..=8`, raised to `>= while_drawing`). |
| `POCKETVIN_DSTORAGE_FAST_PATIENCE` | `false` | `dstorage.rs` | Uses faster draw-gate patience (`80/100 ms` on foot, `25/20 ms` driving) vs stock (`300/500 ms` on foot, `80/40 ms` driving). |
| `POCKETVIN_RDNA3_NATIVE_SHADERS` | `false` | `native/{registry.rs,mod.rs}` | Enables `primary_shade_gfx11` on RDNA 3 (`gfx11`); automatic fallback when OFF. Unvalidated on real Z1E hardware. |
| `POCKETVIN_SYNC_SWAPCHAIN_TEARDOWN` | `false` | `vk/swapchain.rs` | Drops old swapchain synchronously and drains graphics/compute/transfer/sparse queues on recreation (Windows WDDM2 race A/B test). |
| `POCKETVIN_COMPILE_THREADS` | unset (logical CPUs) | `d3d12x/compiler.rs` | Overrides shader-compiler `host_threads()` (`1..=logical`) to reduce 16 GB commit spikes during precompile. |
| `POCKETVIN_COMMIT_HEADROOM_MB` | `0` (off) | `d3d12x/compiler.rs` | Windows commit-charge headroom floor (MiB) before background shader compiles proceed (`4096` recommended for A/B tests on 16 GB). |
| `POCKETVIN_TITLE_OPT` | `false` | `pengvin-game/src/title_opt.rs` | Master opt-in switch for byte-verified guest-CPU micro-optimizations (from `recompdev/tequila`, GPL-3.0-or-later; `extern "win64"` on Linux & Windows). |
| `POCKETVIN_TITLE_OPT_DIV4` | unset (uses `POCKETVIN_TITLE_OPT`) | `title_opt.rs` | Constant `div rcx` (4) → `shr eax, 2` at `+0x4d9f2f8` (full context/helper/table byte verification + rollback). |
| `POCKETVIN_TITLE_OPT_FAST_SCAN` | unset (uses `POCKETVIN_TITLE_OPT`) | `title_opt.rs` | AVX2 128-byte `vptest` sparse scan at `+0x4da9ec0` (full 129-byte verification; preserves exact callback order and zeroing). |
| `POCKETVIN_TITLE_OPT_CAS_ADD` | unset (uses `POCKETVIN_TITLE_OPT`) | `title_opt.rs` | 44-site `[gfxContext+0x12198]` CAS → `LOCK ADD` (12) / `LOCK XADD` (31 full + 1 `XaddNoCmp`), guarded by full-image `.pdata`/unwind/branch interior-target proof, byte verification, and transactional rollback. |
| `POCKETVIN_TITLE_OPT_PSO_CACHE` | unset (uses `POCKETVIN_TITLE_OPT`) | `title_opt.rs` | Per-thread content-keyed 128×2 L1 cache over `+0xb5a5d0` with teardown generation tracking on `+0x2482c70` entry (`extern "win64"`; distinct from `hooks/bvh.rs` `+0x248_3991` call site). |
| `POCKETVIN_TITLE_OPT_PSO_VERIFY` | `false` | `title_opt.rs` | Diagnostic parity check for `POCKETVIN_TITLE_OPT_PSO_CACHE` (always calls `orig` on hits and logs mismatches). Remains `false` even when `POCKETVIN_TITLE_OPT=1`. |
| `POCKETVIN_TITLE_OPT_RT_PREFETCH` | unset (uses `POCKETVIN_TITLE_OPT`) | `title_opt.rs` | Bounded 4-record `prefetcht0` lookahead in the serial RT scene collector (`+0x3262703`, bit-exact hint). |
| `POCKETVIN_TITLE_OPT_STALE_JOB` | unset (uses `POCKETVIN_TITLE_OPT`) | `title_opt.rs` | Skips queued worker jobs (`+0x27EFAC`) whose object vtable pointer lies outside `.rdata`, preventing `+0x27EFBE` crashes; coexists with `spin_fixes.rs` (`extern "win64"`). |
| `POCKETVIN_TITLE_OPT_SCRIPT_RATE` | unset (uses `POCKETVIN_TITLE_OPT`) | `title_opt.rs` | Caps script-reported FPS (`+0x3E87E6E` → `+0x3EAF5D0`) at `60` without changing actual rendering FPS (`extern "win64"`). |

## 4. User-Selectable Graphics Presets (`graphics.preset`)
Separate from core-engine `POCKETVIN_*` flags (which **never** reduce visual quality): `graphics.preset = "handheld_low"` (**Handheld Low**) is an optional, explicit user-selectable preset below `Handheld` (`Series S` base + `Low` GI/textures/vehicle textures, `max_tex_upgrades_per_frame = 3`, `grass_lod = 0.35`, `lod_scale = 0.8`, `shadow_particle_shadows = false`, `motion_blur = false`, `vrsEnabled = true`, `ssro_sample_count = 1`, `manual_mip_bias = 0.0`). Default preset selection is unchanged.

## 5. Rollback
Unset all `POCKETVIN_*` environment variables (or set `POCKETVIN_PROFILE=auto` with no per-feature flags) to return immediately to exact baseline WingVIn v0.1.22 behavior.
