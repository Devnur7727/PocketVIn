# PocketVIn Roadmap Execution Status (`M0–M18`)

> Updated `2026-12-30` on `handheld/core-engine` (base commit `19a3b4d`, **working tree uncommitted per Rule 10**).
> No performance gains claimed; no hardware-dependent exit criteria marked done.

| Milestone | Status | Primary Deliverable | Remaining Blocker / Notes |
| --- | --- | --- | --- |
| **M0** — Baseline & repo integrity | **DONE** | [BASELINE.md](BASELINE.md) | None (read-only audit complete, CI `52680347730` verified) |
| **M1** — Byte-travel audit | **DONE** | [architecture/BYTE_TRAVEL_AUDIT.md](architecture/BYTE_TRAVEL_AUDIT.md) | All 15 paths traced from source |
| **M2** — Correctness & stabilization | **DONE (needs CI)** | [MILESTONE_02_CORRECTNESS.md](MILESTONE_02_CORRECTNESS.md) + `DECODED_CHUNKS` fix in `dstorage/blocks.rs` | Uncommitted; CI runs after explicit commit/push approval |
| **M3** — Trustworthy telemetry | **DONE (needs CI)** | [architecture/DIAGNOSTICS.md](architecture/DIAGNOSTICS.md), `card.rs::RingStats`, `feed.rs` direct/host/wait counters | Added `direct_batches_5s`, `host_batches_5s`, `wait_results_5s`, `ring_hwm_mib`, `ring_in_use_mib`, `ring_wraps_total`; GPU timestamp/pager/readback timers remain future work |
| **M4** — Resource ownership & UMA model | **DONE (docs)** | [MILESTONE_03_04_TELEMETRY_AND_UMA.md](MILESTONE_03_04_TELEMETRY_AND_UMA.md) | 16/24/32 GB runtime validation blocked on hardware |
| **M5** — Smart UMA data movement | **PARTIAL** | [MILESTONE_05_UMA_DATA_MOVEMENT.md](MILESTONE_05_UMA_DATA_MOVEMENT.md) | Call-chain proofs complete; A/B perf blocked on hardware |
| **M6** — DirectStorage & streaming | **PARTIAL** | [MILESTONE_06_07_DSTORAGE_AND_PAGER.md](MILESTONE_06_07_DSTORAGE_AND_PAGER.md) | `DECODED_CHUNKS` race fixed; burst measurements blocked on hardware |
| **M7** — GPU pager & residency | **PARTIAL** | [MILESTONE_06_07_DSTORAGE_AND_PAGER.md](MILESTONE_06_07_DSTORAGE_AND_PAGER.md) | Policy audit complete; LPDDR5 placement perf blocked on hardware |
| **M8** — Global UMA budget | **DONE (needs CI)** | [MILESTONE_08_09_BUDGET_AND_SCHEDULING.md](MILESTONE_08_09_BUDGET_AND_SCHEDULING.md), `residency.rs::vram_low()` | Wired `process_limit_remaining` (`before_limit()` — Linux only, `None` on Windows) + live populated `streaming_cache_bytes` (`DecodedShard::payload_bytes`); `shader_cache_bytes` remains `0` |
| **M9** — Bandwidth-aware scheduling | **PARTIAL** | [MILESTONE_08_09_BUDGET_AND_SCHEDULING.md](MILESTONE_08_09_BUDGET_AND_SCHEDULING.md) | Hooks exist opt-in; Deck/Ally contention measurements blocked on hardware |
| **M10** — Texture/image/layout paths | **PARTIAL** | [MILESTONE_10_11_TEXTURES_AND_SYNC.md](MILESTONE_10_11_TEXTURES_AND_SYNC.md) | Path audit complete; image comparisons blocked on hardware |
| **M11** — Sync & queue efficiency | **PARTIAL** | [MILESTONE_10_11_TEXTURES_AND_SYNC.md](MILESTONE_10_11_TEXTURES_AND_SYNC.md) | Dependency map complete; spin/wait timings blocked on hardware |
| **M12** — RDNA2/RDNA3 shader coverage | **PARTIAL** | [MILESTONE_12_RDNA_SHADERS.md](MILESTONE_12_RDNA_SHADERS.md) | Matrix & CI compile checks green; RDNA3 rendering + `vehicle.mesh` port pending |
| **M13** — Benchmark infrastructure | **DONE (docs)** | [HANDHELD_BENCHMARK_GUIDE.md](HANDHELD_BENCHMARK_GUIDE.md), [MILESTONE_13_14_BENCH_AND_TESTS.md](MILESTONE_13_14_BENCH_AND_TESTS.md) | Requires tester execution on Deck & Ally |
| **M14** — Automated tests & CI | **DONE (needs CI)** | [MILESTONE_13_14_BENCH_AND_TESTS.md](MILESTONE_13_14_BENCH_AND_TESTS.md), `.github/workflows/pocketvin-check.yml` | Added `pengvin-hle` `blocks::tests` & `pengvin-vk` `card::tests` to CI workflow (uncommitted) |
| **M15** — Deck & Ally hardware validation | **BLOCKED** | — | **Requires physical Steam Deck & ROG Ally Z1 Extreme** |
| **M16** — Configuration & UX | **DONE** | [CONFIGURATION.md](CONFIGURATION.md) | Complete env-var & rollback reference |
| **M17** — Integration & upstream maintenance | **BLOCKED** | — | Awaits explicit user commit/push approval & M15 hardware data |
| **M18** — Release readiness | **BLOCKED** | — | Awaits M15 verified results before any release claim |

## Pending User Decisions
1. **Commit/push approval (Rule 10):** approve committing the working tree changes (`dstorage/blocks.rs` M2 `DECODED_CHUNKS` fix + unit test, and the new milestone docs under `docs/`) and pushing to run Linux + Windows CI.
2. **Optional next code step (without hardware):** wire CI `cargo test -p pengvin-hle` (or `--lib`), add `Upload::Ring` vs `Upload::Host` + staging-ring HWM/wrap counters under `POCKETVIN_DIAGNOSTICS=1` (M3 gap), and populate `streaming_cache_bytes` in `residency.rs::vram_low()` (M8 gap).
3. **Hardware validation (M15):** run `POCKETVIN_DIAGNOSTICS=1 PENGVIN_STREAM_TELL=1` baseline + single-flag A/B sweeps on Steam Deck and ROG Ally Z1E.
