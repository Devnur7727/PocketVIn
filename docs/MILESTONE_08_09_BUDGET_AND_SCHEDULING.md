# Milestones 8 & 9 — Global UMA Budget Model & Bandwidth-Aware Scheduling

> Source-verified against `handheld/core-engine` @ `19a3b4d`.

---

## Milestone 8 — Global Unified-Memory Budget Model

### Major Consumers on a 16 GB Shared-RAM Handheld (No Double-Counting)
| Consumer | Typical Reservation / Cap | Backing Type | Double-Count Risk? |
| --- | --- | --- | --- |
| **OS + Driver + Background** | Linux ~1–2 GiB; Win 11 ~2–4 GiB | System RAM | Reflected in `mem::available()` |
| **Title RAM (`backing.rs`)** | Dynamic (largest consumer) | Anonymous `memfd` / paging section | **Yes** if added to GPU heap usage on UMA |
| **Unified GPU pool (`host.rs`)** | `UNIFIED` (default) vs `APU_UNIFIED` (`16 MiB` blocks, opt-in) | Shared UMA heap | Overlaps physical RAM budget |
| **Staging ring (`card.rs:10`)** | `64 MiB` fixed (`16 MiB` batch budget) | `HOST_VISIBLE \| HOST_COHERENT \| HOST_CACHED` | Distinct unless accounted in GPU heap usage |
| **Rust `Shadows` (`shadows.rs`)** | Dynamic (grows with tracked pages) | Process heap RAM | Counted in process RSS only |
| **Param arena twin (`um/arena.rs`)** | `100 MiB` (`CONSTANTS`/`SKINS`/`TABLES`) | Card/UMA memory | Distinct unless `POCKETVIN_DISABLE_ARENA_COPIES=1` |
| **Pager slabs (`pager_vram.rs`)** | `64 MiB` slabs (`8` or `32` spare × `2 MiB` blocks) | Resizable-BAR slab | Overlaps GTT/RAM on APUs |
| **`dstorage` caches (`blocks.rs`)** | `BLOCKS` `128 MiB` + `LARGE` `14 MiB` + `DECODED` up to `512 MiB` base | Process heap RAM | Counted in process RSS only |

### Coordinator (`crates/pengvin-apu/src/memory.rs`)
- Ceiling formula: `min(host_available + reclaimable_cache, process_limit_remaining + reclaimable_cache, gpu_headroom + reclaimable_cache) - safety_margin`.
- Hysteresis: `enter_samples = 2`, `exit_samples = 4`, sampling gate `50 ms`.
- **Unpopulated inputs in `residency.rs::vram_low()`** (must be wired before full global coordination):
  - `process_limit_remaining` (`None`)
  - `streaming_cache_bytes` (`0`)
  - `shader_cache_bytes` (`0`)
- **Known caveat:** `MemoryCoordinator::evaluate()` still classifies `raw` pressure when `profile.is_tight_memory()` (`<= 20 GiB`) even under `ProfileMode::Off`. This has zero runtime effect unless `POCKETVIN_UMA_COORDINATOR=1`.
- **Duration caveat:** `high_pressure_ms` is sampling-based (only accumulates between `vram_low()` calls while `prev_pressure >= High`), not continuous wall-clock monitoring.
- **Visual-quality invariant:** Pressure responses only trim optional caches or defer non-critical work — never lower resolution, LOD, textures, or effects.

---

## Milestone 9 — Bandwidth-Aware Scheduling Analysis

| Subsystem | Current Default (`auto`) | Opt-In Handheld Knob | Shared-TDP / Bandwidth Trade-Off |
| --- | --- | --- | --- |
| **`topology.rs`** | Upstream L3 affinity | `POCKETVIN_TOPOLOGY_SHARE_CACHE=1` | Single-L3 assumption matches 4C Zen 2 Deck & 8C Zen 4 Z1E (verify cache topology on other CPUs) |
| **`work_pool.rs`** | Up to `min(8, logical/2)` threads | `POCKETVIN_WORK_POOL_TUNING=1` (`1` on 4C, `2` on 8C) | Fewer threads reduce LPDDR5 contention & power; risk starving feed/scan bursts |
| **`spin_fixes.rs`** | `CRITICAL_SPIN_CAP = 1024` | `POCKETVIN_SPIN_TUNING=1` (`96`) / `POCKETVIN_CRITICAL_SPIN_CAP` | Less busy-wait TDP burn vs potential wake-up latency jitter |
| **`queue/sender.rs`** | Upstream linger ticks | `POCKETVIN_SENDER_TUNING=1` | Uses `_rdtsc()` spin loops; shorter linger frees CPU/TDP but may change submit batching |
| **`pacing.rs`** | `150 µs` spin tail | `POCKETVIN_PACING_TUNING=1` (`35 µs`) / `POCKETVIN_SPIN_TAIL_NS` | Frame-pacing accuracy vs power/GPU TDP headroom |
| **`compiler.rs`** | `heavy_permits_for_ram()` (`2` on `<= 24 GiB`, `4` on `<= 40`, `8` on `> 40`) | `POCKETVIN_COMPILER_PERMIT_CAP=1` (`1`) | Lower RSS/bandwidth spikes vs potential shader-compile backlog |
| **`dstorage.rs`** | `WORKERS = 8` (`DecodeLimit` scales on 4C) | `PENGVIN_DSTORAGE_WORKERS` | Fewer decoders avoid contending with simulation/GPU copy during bursts |

**Status:** Policy hooks exist and are independently switchable. All optimal thresholds are **BLOCKED: requires hardware profiling** on 4C/8T 15 W Steam Deck and 8C/16T 15 W/25 W ROG Ally Z1E.
