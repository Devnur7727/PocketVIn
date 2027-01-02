# PocketVIn Roadmap Execution Status (`M0–M18`)

> Updated `2027-01-02` on `handheld/core-engine` (**51** commits pushed at `9f0a23a`, CI [`53325913058`](https://github.com/Devnur7727/PocketVIn/actions/runs/53325913058) **double green**; pushing docs-sync commit 52 — docs-only commits do not trigger CI).
> No performance gains claimed; no hardware-dependent exit criteria marked done.

| Milestone | Status | Primary Deliverable | Remaining Blocker / Notes |
| --- | --- | --- | --- |
| **M0** — Baseline & repo integrity | **DONE** | [BASELINE.md](BASELINE.md) | Synced to `9f0a23a` (`51` ahead pushed, `0` behind; docs-sync commit 52 next) |
| **M1** — Byte-travel audit | **DONE** | [architecture/BYTE_TRAVEL_AUDIT.md](architecture/BYTE_TRAVEL_AUDIT.md) | All 15 paths traced from source |
| **M2** — Correctness & stabilization | **DONE** | [MILESTONE_02_CORRECTNESS.md](MILESTONE_02_CORRECTNESS.md), `DECODED_CHUNKS` fix, `MenuFacts::rdna()` handheld IDs, `ProfileMode::Off` guard | `DECODED_CHUNKS`, handheld IDs (`0x163F`, `0x1435`, `0x15C8`, `0x1901`), and `ProfileMode::Off` guard all CI-verified (through `53325913058`) |
| **M3** — Trustworthy telemetry | **DONE** | [architecture/DIAGNOSTICS.md](architecture/DIAGNOSTICS.md), `card.rs::RingStats`, `feed.rs`, `ExtraDiagStats`, Windows dirty/futex/UM telemetry (`9f0a23a`) | Opt-in Windows dirty-tracking (`mem_windows.rs`), futex contention (`futex_windows.rs`, gated by `PENGVIN_TEST_WAIT_COST`), and UM fallback (`um.rs`) telemetry added in `9f0a23a` (GPU timestamp queries remain future work) |
| **M4** — Resource ownership & UMA model | **DONE (docs)** | [MILESTONE_03_04_TELEMETRY_AND_UMA.md](MILESTONE_03_04_TELEMETRY_AND_UMA.md) | 16/24/32 GB runtime validation blocked on hardware |
| **M5** — Smart UMA data movement | **PARTIAL** | [MILESTONE_05_UMA_DATA_MOVEMENT.md](MILESTONE_05_UMA_DATA_MOVEMENT.md) | Call-chain proofs complete; A/B perf blocked on hardware |
| **M6** — DirectStorage & streaming | **PARTIAL** | [MILESTONE_06_07_DSTORAGE_AND_PAGER.md](MILESTONE_06_07_DSTORAGE_AND_PAGER.md), opt-in `POCKETVIN_DSTORAGE_*` priority/throttle knobs | `DECODED_CHUNKS` race fixed; opt-in `WORKER_NICE`/`WHILE_DRAWING`/`SIX_CORES`/`FAST_PATIENCE` controls added (stock defaults unchanged; A/B measurements blocked on hardware) |
| **M7** — GPU pager & residency | **PARTIAL** | [MILESTONE_06_07_DSTORAGE_AND_PAGER.md](MILESTONE_06_07_DSTORAGE_AND_PAGER.md) | Policy audit complete; LPDDR5 placement perf blocked on hardware |
| **M8** — Global UMA budget | **DONE** | [MILESTONE_08_09_BUDGET_AND_SCHEDULING.md](MILESTONE_08_09_BUDGET_AND_SCHEDULING.md), `residency.rs::vram_low()` | Uses `before_limit()` (Linux cgroup v2; `None` on Windows) + `decoded_allocated_live_bytes()` (`Vec::capacity()` upper bound); `shader_cache_bytes` remains `0` |
| **M9** — Bandwidth-aware scheduling | **PARTIAL** | [MILESTONE_08_09_BUDGET_AND_SCHEDULING.md](MILESTONE_08_09_BUDGET_AND_SCHEDULING.md) | Hooks exist opt-in; Deck/Ally contention measurements blocked on hardware |
| **M10** — Texture/image/layout paths | **PARTIAL** | [MILESTONE_10_11_TEXTURES_AND_SYNC.md](MILESTONE_10_11_TEXTURES_AND_SYNC.md) | Path audit complete; image comparisons blocked on hardware |
| **M11** — Sync & queue efficiency | **PARTIAL** | [MILESTONE_10_11_TEXTURES_AND_SYNC.md](MILESTONE_10_11_TEXTURES_AND_SYNC.md) | Dependency map complete; spin/wait timings blocked on hardware |
| **M12** — RDNA2/RDNA3 shader coverage | **PARTIAL** | [MILESTONE_12_RDNA_SHADERS.md](MILESTONE_12_RDNA_SHADERS.md), opt-in `primary_shade_gfx11` | `primary_shade_gfx11` excluded from `native::hash()` when OFF (preserves WingVIn `v0.1.22` warmup compatibility); RDNA3 rendering validation + `vehicle.mesh` port pending |
| **M13** — Benchmark infrastructure | **DONE (docs)** | [HANDHELD_BENCHMARK_GUIDE.md](HANDHELD_BENCHMARK_GUIDE.md), [MILESTONE_13_14_BENCH_AND_TESTS.md](MILESTONE_13_14_BENCH_AND_TESTS.md) | Requires tester execution on Deck & Ally |
| **M14** — Automated tests & CI | **DONE** | [MILESTONE_13_14_BENCH_AND_TESTS.md](MILESTONE_13_14_BENCH_AND_TESTS.md), `.github/workflows/pocketvin-check.yml` | Double-green verified (`53325913058`, `9f0a23a`): `d3d12x::native::hash_tests` + `cargo check -p pengvin` on both OSes; `mem::dirty::dirty_stats_tests` + `futex::tests` passed on Windows (`skipped` on Linux) |
| **M15** — Deck & Ally hardware validation | **BLOCKED** | — | **Requires physical Steam Deck & ROG Ally Z1 Extreme** |
| **M16** — Configuration & UX | **DONE** | [CONFIGURATION.md](CONFIGURATION.md) | Includes explicit user-selectable `graphics.preset = "handheld_low"` (`Preset::HandheldLow`; default preset unchanged) |
| **M17** — Integration & upstream maintenance | **BLOCKED** | — | Awaits M15 hardware data |
| **M18** — Release readiness | **BLOCKED** | — | Awaits M15 verified results before any release claim |

## Pending Hardware Validation
1. **PSO cache & Tequila v2.0.0 audits:** [architecture/PSO_CACHE_LIFECYCLE_AUDIT.md](architecture/PSO_CACHE_LIFECYCLE_AUDIT.md) (keep `POCKETVIN_TITLE_OPT_PSO_CACHE=0` until parity-tested) and [architecture/TEQUILA_V2_AUDIT.md](architecture/TEQUILA_V2_AUDIT.md) (`water-texel` hook point found at `backend.rs:2420`, blocked on retail shader bytes; pager-walker 1 ms budget noted as follow-up).
2. **No-hardware note:** `fast-bcpack 0.2.0 → 0.2.1` waits for a host with `cargo` to update `Cargo.lock`. `priority_scan` (`+0x4d9_d9f0..+0x4d9_daa1`) overlaps `spin_fixes.rs::MPMC_POP_AT` (`+0x4D9_DA60`) and `fast_tanf` is not bit-exact — both intentionally skipped.
3. **Hardware validation (M15):** run `POCKETVIN_DIAGNOSTICS=1 PENGVIN_STREAM_TELL=1` baseline + single-flag A/B sweeps on Steam Deck and ROG Ally Z1E. On Windows 11, collect futex contention metrics with `POCKETVIN_DIAGNOSTICS=1 PENGVIN_TEST_WAIT_COST=1` before building any sorted lock-free VEH lookup, batched wake drain, or Mesa `wddm2` patch.
