# Milestones 13 & 14 — Benchmark Infrastructure & Automated Test/CI Matrix

> Source-verified against `handheld/core-engine` @ `19a3b4d`.

---

## Milestone 13 — Reproducible Benchmark Procedure
See [HANDHELD_BENCHMARK_GUIDE.md](HANDHELD_BENCHMARK_GUIDE.md) and [architecture/DIAGNOSTICS.md](architecture/DIAGNOSTICS.md).

### Mandatory Run Metadata Checklist
- Device model (`Steam Deck LCD/OLED` or `ROG Ally Z1 Extreme`) & RAM size (`16` / `24` / `32` GB)
- OS / kernel / build (`SteamOS`, `Bazzite`, or `Windows 11` version)
- Driver version / Mesa `radv-build-id` (keep Deck and Ally builds separate)
- UMA buffer size (Ally: e.g. `6 GB` fixed across trials) & locked TDP (`10 W` / `15 W` / `25 W`)
- Exact PocketVIn commit SHA + exact `POCKETVIN_*` / `PENGVIN_*` env vars
- Warm-up duration + minimum **3 repeated trials** per config (report median + min/max spread)
- Fixed route, resolution, and **identical graphics preset** (never compare different visual settings)

### Required Measurements
- Average FPS, **1% low**, **0.1% low**, and frame-time spike count
- CPU frame time vs GPU busy time
- RSS, GTT/VRAM, swap rate, `PENGVIN_STREAM_TELL=1` output
- `POCKETVIN_DIAGNOSTICS=1` output (5 s interval + cumulative + gauge fields — run one extra pass with diagnostics **unset** to bound mutex/log overhead)
- Temperature and sustained package power (where available)

**Rule:** Never treat CI build timings as hardware benchmarks.

---

## Milestone 14 — Automated Tests & CI Coverage Matrix

### Currently Executed in CI (`.github/workflows/pocketvin-check.yml`, Linux + Windows)
| Check | Scope | Proves | Does **NOT** Prove |
| --- | --- | --- | --- |
| `cargo test -p pengvin-apu` | Profile, hysteresis, duration, trim/chunk accounting, 50 ms gate, `ProfileMode::Off` vs `Deck` | Policy math & deterministic state transitions | Live OS syscalls, Vulkan memory budgets, FPS |
| `cargo check -p pengvin-{apu,linux,game,vk,gpu,hle}` | 6 modified core crates | Compilation & type safety on Linux + Windows | Runtime correctness, linking, release builds |
| `glslangValidator -V --target-env vulkan1.3` | `primary_shade.comp`, `irradiance_cache_shade_verify.comp`, `vehicle.frag` (`GFX11`) | GLSL syntax, includes, Vulkan 1.3 SPIR-V emission | Rendered image correctness, GPU perf, RDNA3 driver quirks |

### Added in Working Tree (Uncommitted, Pending Approval)
- `crates/pengvin-hle/src/modules/dstorage/blocks.rs`: `chunk_counter_tracks_insert_retire_and_shrink_without_lost_updates` (`apply_chunk_delta_to` unit test for M2 C1 fix).

### Recommended CI Expansions (Hardware-Free, Next Approved PR)
1. Expand `cargo test` in CI to include non-ignored tests in `pengvin-hle` (runs our new `blocks.rs` test!), `pengvin-vk::vk::feed::card::tests` (`ring_room_up_to_wraps_and_respects_min_len`), and `pengvin-vk` non-`#[ignore]` tests.
2. Add `paths:` triggers for `crates/pengvin-shader/**` and `crates/pengvin-core/**` if edited.
3. Add `cargo fmt --check` on modified crates.
4. Keep all **40** `#[ignore]` tests explicitly categorized (Vulkan/RADV hardware, Linux `userfaultfd`, retail title files, host assets — see [BASELINE.md](BASELINE.md)).
