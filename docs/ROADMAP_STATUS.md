# PocketVIn Roadmap Execution Status (`M0–M18`)

> Updated `2027-01-01` on `handheld/core-engine` (43 commits ahead of `main` at `91c4cb4`, CI [`53154297261`](https://github.com/Devnur7727/PocketVIn/actions/runs/53154297261) **double green** including Windows `card::tests`/`host::tests` and `primary_shade_gfx11` compilation; adding opt-in `title_opt.rs` `div4` + AVX2 sparse scan from `recompdev/tequila`).
> No performance gains claimed; no hardware-dependent exit criteria marked done.

| Milestone | Status | Primary Deliverable | Remaining Blocker / Notes |
| --- | --- | --- | --- |
| **M0** — Baseline & repo integrity | **DONE** | [BASELINE.md](BASELINE.md) | Synced to `2ef332a` + handheld detection / `ProfileMode::Off` / `Preset::HandheldLow` batch |
| **M1** — Byte-travel audit | **DONE** | [architecture/BYTE_TRAVEL_AUDIT.md](architecture/BYTE_TRAVEL_AUDIT.md) | All 15 paths traced from source |
| **M2** — Correctness & stabilization | **DONE** | [MILESTONE_02_CORRECTNESS.md](MILESTONE_02_CORRECTNESS.md), `DECODED_CHUNKS` fix, `MenuFacts::rdna()` handheld IDs, `ProfileMode::Off` guard | `DECODED_CHUNKS` CI-verified (`52701202972`); handheld IDs (`0x163F`, `0x1435`, `0x15C8`, `0x1901`) & `ProfileMode::Off` guard queued for CI |
| **M3** — Trustworthy telemetry | **DONE** | [architecture/DIAGNOSTICS.md](architecture/DIAGNOSTICS.md), `card.rs::RingStats`, `feed.rs`, `ExtraDiagStats` | Lock-free `pager_copy_fenced_mib_5s`, `pager_places_5s`, `pager_unbinds_5s`, `readback_linear_mib_5s`, `residency_settle_{calls,ms}_5s` committed in `9ad4573` (GPU timestamp queries remain future work) |
| **M4** — Resource ownership & UMA model | **DONE (docs)** | [MILESTONE_03_04_TELEMETRY_AND_UMA.md](MILESTONE_03_04_TELEMETRY_AND_UMA.md) | 16/24/32 GB runtime validation blocked on hardware |
| **M5** — Smart UMA data movement | **PARTIAL** | [MILESTONE_05_UMA_DATA_MOVEMENT.md](MILESTONE_05_UMA_DATA_MOVEMENT.md) | Call-chain proofs complete; A/B perf blocked on hardware |
| **M6** — DirectStorage & streaming | **PARTIAL** | [MILESTONE_06_07_DSTORAGE_AND_PAGER.md](MILESTONE_06_07_DSTORAGE_AND_PAGER.md), opt-in `POCKETVIN_DSTORAGE_*` priority/throttle knobs | `DECODED_CHUNKS` race fixed; opt-in `WORKER_NICE`/`WHILE_DRAWING`/`SIX_CORES`/`FAST_PATIENCE` controls added (stock defaults unchanged; A/B measurements blocked on hardware) |
| **M7** — GPU pager & residency | **PARTIAL** | [MILESTONE_06_07_DSTORAGE_AND_PAGER.md](MILESTONE_06_07_DSTORAGE_AND_PAGER.md) | Policy audit complete; LPDDR5 placement perf blocked on hardware |
| **M8** — Global UMA budget | **DONE** | [MILESTONE_08_09_BUDGET_AND_SCHEDULING.md](MILESTONE_08_09_BUDGET_AND_SCHEDULING.md), `residency.rs::vram_low()` | Uses `before_limit()` (Linux cgroup v2; `None` on Windows) + `decoded_allocated_live_bytes()` (`Vec::capacity()` upper bound); `shader_cache_bytes` remains `0` |
| **M9** — Bandwidth-aware scheduling | **PARTIAL** | [MILESTONE_08_09_BUDGET_AND_SCHEDULING.md](MILESTONE_08_09_BUDGET_AND_SCHEDULING.md) | Hooks exist opt-in; Deck/Ally contention measurements blocked on hardware |
| **M10** — Texture/image/layout paths | **PARTIAL** | [MILESTONE_10_11_TEXTURES_AND_SYNC.md](MILESTONE_10_11_TEXTURES_AND_SYNC.md) | Path audit complete; image comparisons blocked on hardware |
| **M11** — Sync & queue efficiency | **PARTIAL** | [MILESTONE_10_11_TEXTURES_AND_SYNC.md](MILESTONE_10_11_TEXTURES_AND_SYNC.md) | Dependency map complete; spin/wait timings blocked on hardware |
| **M12** — RDNA2/RDNA3 shader coverage | **PARTIAL** | [MILESTONE_12_RDNA_SHADERS.md](MILESTONE_12_RDNA_SHADERS.md), opt-in `primary_shade_gfx11` | `primary_shade_gfx11` registered behind `POCKETVIN_RDNA3_NATIVE_SHADERS=1` (default OFF); RDNA3 rendering validation + `vehicle.mesh` port pending |
| **M13** — Benchmark infrastructure | **DONE (docs)** | [HANDHELD_BENCHMARK_GUIDE.md](HANDHELD_BENCHMARK_GUIDE.md), [MILESTONE_13_14_BENCH_AND_TESTS.md](MILESTONE_13_14_BENCH_AND_TESTS.md) | Requires tester execution on Deck & Ally |
| **M14** — Automated tests & CI | **DONE** | [MILESTONE_13_14_BENCH_AND_TESTS.md](MILESTONE_13_14_BENCH_AND_TESTS.md), `.github/workflows/pocketvin-check.yml` | Double-green verified (`53154297261`): runs `pengvin-apu`, `dstorage::blocks::tests`, `handheld_low_tests`, `card::tests`, `host::tests` (both OSes), plus `title_opt::tests` added next |
| **M15** — Deck & Ally hardware validation | **BLOCKED** | — | **Requires physical Steam Deck & ROG Ally Z1 Extreme** |
| **M16** — Configuration & UX | **DONE** | [CONFIGURATION.md](CONFIGURATION.md) | Includes explicit user-selectable `graphics.preset = "handheld_low"` (`Preset::HandheldLow`; default preset unchanged) |
| **M17** — Integration & upstream maintenance | **BLOCKED** | — | Awaits M15 hardware data |
| **M18** — Release readiness | **BLOCKED** | — | Awaits M15 verified results before any release claim |

## Pending Hardware Validation
1. **CI verification:** confirm Linux + Windows CI passes on the `Preset::HandheldLow` + handheld RDNA ID + `ProfileMode::Off` commit. Note `apps/pengvin` is not compiled by `pocketvin-check.yml`.
2. **Hardware validation (M15):** run `POCKETVIN_DIAGNOSTICS=1 PENGVIN_STREAM_TELL=1` baseline + single-flag A/B sweeps on Steam Deck and ROG Ally Z1E.
