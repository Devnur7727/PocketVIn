# PocketVIn Baseline & Repository Integrity Report (Milestone 0)

> Updated `2027-01-02` against branch `handheld/core-engine`.
> Every claim below is tied directly to an exact git command, source file, or GitHub Actions CI run.

---

## 1. Repository Identity

| Field | Verified Value |
| --- | --- |
| Local path | `/data/user/0/com.agy/files/PocketVIn` |
| `origin` | `https://github.com/Devnur7727/PocketVIn.git` |
| `upstream` | `https://seed.radicle.garden/z3LpR11DDTA6XyYrPfBAXGt4DGCho.git` |
| Base (`main`) | `5431e8fe083d0e3f722e3e68a18c86b11511923f` — `chore: import WingVIn v0.1.19 base (12f49f4577ebb15386f9021e3c7775c4697507d4)` |
| Upstream sync | **WingVIn `v0.1.22`** (`a26a45f3ec0cf0886e57bbae1ba4ed9b887c51e5`, core applied via `git apply --3way` excluding `README.md`, `Cargo.toml`/`Cargo.lock` `vise` member, and `mods/vise/` sources; 589-byte `mods/vise/icon.svg` kept for `mod_builds.rs:180`; auto-updater endpoints cleared) |
| Active branch | `handheld/core-engine` |
| `HEAD` (pushed next) | `9f0a23a` + docs sync *(52 commits ahead of `main`)* |
| `origin/handheld/core-engine` (prior to push) | `9f0a23a` |
| Commits ahead of `main` | **51** pushed (`9f0a23a`, CI [`53325913058`](https://github.com/Devnur7727/PocketVIn/actions/runs/53325913058) **double green**), **52** after docs-sync commit |
| Rust toolchain | `1.100.1` (`rustfmt`, `clippy`, profile `minimal` — `rust-toolchain.toml`) |

---

## 2. Commit Summary Since Base (`main..9f0a23a`, 51 Commits + Docs Sync)

| # | SHA | Category | Summary of Change |
| --- | --- | --- | --- |
| 1 | `8447474` | docs | Added `docs/HANDHELD_ENGINE_PLAN.md` |
| 2 | `ad9fc4b` | docs | Rebranded handheld fork to PocketVIn (`docs/POCKETVIN.md`) |
| 3 | `cf72043` | feat | Added zero-dep `crates/pengvin-apu/` (`profile`, `memory`, `cpu`, `telemetry`, `lib`) |
| 4 | `878c3eb` | feat | Wired initial APU pool/reserve/dstorage/start_heaps/no_shadow hooks *(defaults later restored to OFF in `d047c90`)* |
| 5 | `643aa81` | feat | Wired topology/work_pool/spin_fixes/sender/pacing/compiler hooks *(defaults later restored to OFF in `d047c90`)* |
| 6 | `706fd12` | docs/ci | Added `docs/RDNA3_AND_DRIVER_AUDIT.md` and `.github/workflows/pocketvin-check.yml` |
| 7 | `6298acc` | fix | Replaced stray `blocks::RESERVE` references in `dstorage.rs` with `blocks::reserve_bytes()` |
| 8 | `02b075a` | ci | Fixed Linux `libvulkan-dev` package name and added Windows `glslangValidator` step |
| 9 | `4f750ae` | fix/ci | Guarded Windows-only `own_driver::outside_card()` in `crates/pengvin-vk/src/speed_log.rs` (`#[cfg(windows)]`); pinned Windows `glslang` 16.7.0 |
| 10 | `83b884f` | docs | Noted existing `GFX11` branches in `RDNA3_AND_DRIVER_AUDIT.md`; added `docs/HANDHELD_BENCHMARK_GUIDE.md` |
| 11 | `89d5f7c` | ci | Added `glslang.exe` → `glslangValidator.exe` copy alias on Windows CI |
| 12 | `f90a146` | ci | Set `RUSTFLAGS="-C target-cpu=x86-64-v3"` and bumped cache key to `pocketvin-v2-*` |
| 13 | `00736a5` | docs | Added `AGENTS.md` and `docs/PROJECT_RULES.md` |
| 14 | `49ad603` | docs | Added `docs/architecture/{README,MEMORY_AND_FEED,CPU_SCHEDULING_AND_PACING,GPU_SHADERS_AND_REPLAY,STREAMING_AND_DSTORAGE}.md` |
| 15 | `cfbce8c` | feat | Added always-opt-in `POCKETVIN_DISABLE_ARENA_COPIES` (`um/arena.rs::Part::wanted()`) |
| 16 | `d047c90` | fix | Replaced `LazyLock<bool>` with explicit `DetectionState`; restored **conservative OFF defaults** under `POCKETVIN_PROFILE=auto`; wired 50 ms throttled `update_memory_snapshot()` into `residency.rs::vram_low()` (behind `POCKETVIN_UMA_COORDINATOR`) |
| 17 | `7809cec` | feat | Added opt-in `POCKETVIN_DIAGNOSTICS=1` feed counters in `vk/feed.rs` |
| 18 | `b3d3918` | feat | Wired opt-in `POCKETVIN_UMA_COORDINATOR=1` pressure hooks into `um.rs` and `dstorage/blocks.rs` |
| 19 | `1b35346` | docs | Updated `GFX11` conditional-branch audit notes in `GPU_SHADERS_AND_REPLAY.md` |
| 20 | `4ed21a1` | docs | Added `assets/pocketvin-logo.png` and updated public WIP `README.md` |
| 21 | `66a040d` | fix | Renamed `pages_scanned`/`dirty_pages`/`shadow_ops` in `feed.rs`; added `CoordinatorStats`, `record_trim_request()`, `record_decoded_cache()` |
| 22 | `9d16902` | feat | Separated 5 s interval vs cumulative coordinator metrics; renamed `decoded_chunk_storage_*`; added 5 deterministic `RuntimeState` unit tests and `docs/architecture/DIAGNOSTICS.md` |
| 23 | `a1bd4aa` | docs | Fixed stale notes in `GPU_SHADERS_AND_REPLAY.md` (`list/commands.rs`, `GFX11` registry, `POCKETVIN_SLIM_RESERVE`) and documented `trim_decoded()` trigger caveat |
| 24 | `9538a8e` | docs | Documented `d3d12x/frame/` gating (`FRAME_COMPILER` = `Never` + `nvidia::plan()`), `DirtyStages` pruning, and `queue/sender.rs` spin/present notes |
| 25 | `520953e` | ci | Added compile-only `glslangValidator -V --target-env vulkan1.3` validation of candidate `GFX11` shaders on Linux and Windows |
| 26 | `46c9fa9` | feat | Added `DECODED_NONEMPTY` + `should_trim_decoded_for_coordinator()` in `dstorage/blocks.rs` / `dstorage.rs` (opt-in under `POCKETVIN_UMA_COORDINATOR=1`) |
| 27 | `19a3b4d` | docs | Added `POCKETVIN_DIAGNOSTICS=1` to baseline/bundle commands in `HANDHELD_BENCHMARK_GUIDE.md` |
| 28 | `4112089` | fix/feat | Replaced `DECODED_NONEMPTY` with atomic `DECODED_CHUNKS` + live payload counter, added `RingStats` & direct/host/wait counters, wired `vram_low()` inputs, expanded CI tests |
| 29 | `ac13357` | docs | Added `ROADMAP.md`, `BASELINE.md`, `BYTE_TRAVEL_AUDIT.md`, `M2–M16` reports, `CONFIGURATION.md` |
| 30 | `b8d9aad` | ci | Scoped `pengvin-vk` `card::tests` to Linux only (upstream WingVIn v0.1.19 Windows `#[cfg(test)]` bug) while keeping `dstorage blocks::tests` on both OSes |
| 31 | `c6d0973` | feat/test | Tracked decoded `allocated_bytes` (`Vec::capacity()`) separately from `payload_bytes`, fed `decoded_allocated_live_bytes()` to `residency.rs::vram_low()`, added multi-threaded `concurrent_insert_and_trim_keep_counters_exact` test |
| 32 | `b7b9ed9` | docs | Synced `BASELINE.md`, `ROADMAP_STATUS.md`, milestone audits, `DIAGNOSTICS.md`, and `RDNA3_AND_DRIVER_AUDIT.md` default-flag table |
| 33 | `9ad4573` | feat | Added lock-free opt-in `ExtraDiagStats` (`pager_copy_fenced_mib_5s`, `pager_places_5s`, `pager_unbinds_5s`, `readback_linear_mib_5s`, `residency_settle_{calls,ms}_5s`) |
| 34 | `2ef332a` | docs | Synced baseline to `b7b9ed9` and documented `ExtraDiagStats` telemetry fields |
| 35 | `30c7ac5` | feat | Added explicit user-selectable `Preset::HandheldLow` (`graphics.preset = "handheld_low"`) |
| 36 | `794fe83` | fix | Added missing handheld RDNA IDs (`0x163F`, `0x1435`, `0x15C8`, `0x1901`), guarded `ProfileMode::Off`, expanded CI tests |
| 37 | `9d8c8c9` | chore | Synced WingVIn `v0.1.20`–`v0.1.21` (`602a0a2`) with PocketVIn APU hooks intact; CI `52834587684` double green |
| 38 | `4777e8c` | chore | Synced core WingVIn `v0.1.22` (`a26a45f`) excluding `mods/vise/` sources (kept 589-byte `icon.svg`) |
| 39 | `86a20e1` | fix | Skipped coordinator memory sampling in `residency.rs::vram_low()` when disabled; CI `53151427499` double green |
| 40 | `e81469f` | feat | Added opt-in `POCKETVIN_DSTORAGE_{WORKER_NICE,WHILE_DRAWING,SIX_CORES,FAST_PATIENCE}` overrides |
| 41 | `7f77cc4` | ci | Enabled `pengvin-vk` `card::tests` and `host::tests` on Windows CI too |
| 42 | `f2628c1` | feat | Added opt-in `primary_shade_gfx11`, sync swapchain teardown, compile-thread/commit guards, and `placed.rs` retry log |
| 43 | `91c4cb4` | fix | Replaced `u64::saturating_shl` with `saturating_mul(1 << 20)` in `pengvin-apu`; CI `53154297261` double green |
| 44 | `6f4a75b` | feat | Ported opt-in `title_opt.rs` `div4` + AVX2 sparse scan (`extern "win64"`) and added `title_opt::tests` to CI (`53156670801` double green) |
| 45 | `ae6f2a3` | feat | Ported opt-in 44-site `[gfxContext+0x12198]` CAS → `LOCK ADD`/`LOCK XADD` patch + self-contained `mod x86` interior-target verifier |
| 46 | `9e0299f` | feat | Ported opt-in `+0xb5a5d0` per-thread content-keyed PSO L1 cache + `+0x2482c70` entry teardown generation hook (`extern "win64"`; CI `53160353809` double green) |
| 47 | `305fa4e` | feat | Ported opt-in `+0x3262703` bounded 4-record RT collector `prefetcht0` lookahead (skipped overlapping `priority_scan` and non-bit-exact `fast_tanf`; CI `53162003935` double green) |
| 48 | `20103fc` | fix/docs | Fixed `native::hash()` so default PocketVIn shares WingVIn `v0.1.22` warmup stamp; added `docs/architecture/PSO_CACHE_LIFECYCLE_AUDIT.md` and synced baseline (CI `53166194045` double green; `cargo check -p pengvin` workflow edit kept locally pending `workflow` scope) |
| 49 | `d285b8a` | feat/docs | Ported opt-in `stale_job` (`+0x27EFAC`) and `script_rate` (`+0x3E87E6E`) from `tequila v2.0.0` (`extern "win64"`) and added `docs/architecture/TEQUILA_V2_AUDIT.md` (CI `53257333988` double green) |
| 50 | `c0d280a` | ci/docs | Expanded `.github/workflows/pocketvin-check.yml` to trigger on `apps/pengvin/**`, `pengvin-core/**`, `pengvin-loader/**` and run `d3d12x::native::hash_tests` + `cargo check -p pengvin` (CI `53258315651` double green) |
| 51 | `9f0a23a` | feat/ci | Added opt-in Windows dirty-tracking, futex contention, and UM fallback telemetry (`mem_windows.rs`, `futex_windows.rs`, `um.rs`, `feed.rs`) + Windows CI snapshot unit tests (CI `53325913058` double green) |
| 52 | *(next)* | docs | Synced `DIAGNOSTICS.md`, `BASELINE.md`, `ROADMAP_STATUS.md`, and `TEQUILA_V2_AUDIT.md` (water-texel hook audit) to `9f0a23a` / CI `53325913058` |

---

## 3. CI Workflow & Verified Coverage

Single workflow file: [`.github/workflows/pocketvin-check.yml`](../.github/workflows/pocketvin-check.yml)

- **Triggers:** push to `handheld/core-engine` matching `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `crates/{pengvin-apu,pengvin-core,pengvin-loader,pengvin-linux,pengvin-game,pengvin-vk,pengvin-gpu,pengvin-hle}/**`, `apps/pengvin/**`, `.github/workflows/pocketvin-check.yml`, or `workflow_dispatch`.
- **Note:** `docs/**`, `crates/pengvin-win32/**`, `crates/pengvin-shader/**`, and `patches/**` do **not** trigger CI on their own.
- **Matrix:** `ubuntu-latest` (`Linux (Steam Deck path)`) and `windows-latest` (`Windows (ROG Ally Z1E path)`).
- **Environment:** `RUSTFLAGS="-C target-cpu=x86-64-v3"`, Rust `1.100.1`, cache key `pocketvin-v2-${{ runner.os }}`, `timeout-minutes: 35`.
- **Steps executed:**
  1. `cargo test -p pengvin-apu`, `dstorage::blocks::tests`, `handheld_low_tests`, 18 `title_opt::tests`, `card::tests`, `host::tests`, and `d3d12x::native::hash_tests` (Linux + Windows)
  2. Windows only (`skipped` on Linux): `cargo test -p pengvin-linux --lib mem::dirty::dirty_stats_tests` and `cargo test -p pengvin-linux --lib futex::tests` *(validate snapshot/reset counter logic only)*
  3. `cargo check -p pengvin-apu -p pengvin-linux -p pengvin-game -p pengvin-vk -p pengvin-gpu -p pengvin-hle` and `cargo check -p pengvin`
  4. Compile-only `glslangValidator -V --target-env vulkan1.3` check for candidate `GFX11` shaders (`primary_shade.comp`, `irradiance_cache_shade_verify.comp`, `vehicle.frag` variants)

### Recent Verified CI Runs (GitHub Actions API)

| Run ID | SHA | Status | Conclusion | Created (UTC) |
| --- | --- | --- | --- | --- |
| `53325913058` | `9f0a23a` | `completed` | `success` | `2027-01-02T16:57:50Z` *(completed; double green: Windows passed `mem::dirty::dirty_stats_tests` + `futex::tests` while Linux properly skipped that step; both passed `cargo check -p pengvin`, all core tests, and GFX11 shader compile checks)* |
| `53258315651` | `c0d280a` | `completed` | `success` | `2027-01-02T06:09:48Z` *(double green: verified `d3d12x::native::hash_tests` and full `cargo check -p pengvin` on Linux + Windows)* |
| `53257333988` | `d285b8a` | `completed` | `success` | `2027-01-02T06:07:38Z` *(double green: verified `stale_job` `#[unsafe(naked)] extern "win64"` + `script_rate`, all 18 `title_opt::tests`, `card::tests`, `host::tests`, 6-crate `cargo check`, and GFX11 shader compile checks)* |
| `53166194045` | `20103fc` | `completed` | `success` | `2027-01-01T16:38:54Z` *(double green: verified `native::hash()` WingVIn warmup-compatibility fix, 17 `title_opt::tests`, `card::tests`, `host::tests`, 6-crate `cargo check`, and GFX11 shader compile checks)* |
| `53162003935` | `305fa4e` | `completed` | `success` | `2027-01-01T16:05:11Z` *(double green: Linux + Windows passed `pengvin-apu`, `dstorage::blocks::tests`, `handheld_low_tests`, all 17 `title_opt::tests` incl. `rt_collector`, `card::tests`, `host::tests`, 6-crate `cargo check`, and GFX11 shader compile checks)* |
| `53160353809` | `9e0299f` | `completed` | `success` | `2027-01-01T15:51:29Z` *(double green: Linux + Windows passed `pengvin-apu`, `dstorage::blocks::tests`, `handheld_low_tests`, all 16 `title_opt::tests` incl. 44-site CAS + PSO L1 cache, `card::tests`, `host::tests`, 6-crate `cargo check`, and GFX11 shader compile checks)* |
| `53156670801` | `6f4a75b` | `completed` | `success` | `2027-01-01T15:19:13Z` *(double green: Linux + Windows passed `pengvin-apu`, `dstorage::blocks::tests`, `handheld_low_tests`, `title_opt::tests`, `card::tests`, `host::tests`, 6-crate `cargo check`, and GFX11 shader compile checks)* |
| `53154297261` | `91c4cb4` | `completed` | `success` | `2027-01-01T14:57:38Z` *(double green: includes `pengvin-vk` `card::tests` & `host::tests` on Windows + Linux, `primary_shade_gfx11` build, opt-in `dstorage`/Windows controls)* |
| `53151427499` | `86a20e1` | `completed` | `success` | `2027-01-01T14:33:13Z` *(double green: includes core WingVIn `v0.1.22` sync + `vram_low()` zero-overhead guard)* |
| `52834587684` | `9d8c8c9` | `completed` | `success` | `2026-12-30` *(double green: includes `v0.1.21` sync, `handheld_low_tests`, `host::tests` on Linux, `ProfileMode::Off` guard)* |
| `52701202972` | `b7b9ed9` | `completed` | `success` | `2026-12-30T07:14:09Z` *(double green: includes `concurrent_insert_and_trim_keep_counters_exact` on both OSes & `card::tests` on Linux)* |
| `52695593069` | `b8d9aad` | `completed` | `success` | `2026-12-30T06:33:29Z` *(double green: Linux includes `card::tests`)* |
| `52694508832` | `ac13357` | `completed` | `failure` | `2026-12-30T06:25:33Z` *(Linux passed; Windows hit upstream `pengvin-vk` `#[cfg(test)]` bug)* |
| `52680347730` | `19a3b4d` | `completed` | `success` | `2026-12-30T04:37:24Z` |
| `52621783176` | `9538a8e` | `completed` | `success` | `2026-12-29T21:53:15Z` |
| `52618953287` | `66a040d` | `completed` | `success` | `2026-12-29T21:36:12Z` |
| `52616410442` | `1b35346` | `completed` | `success` | `2026-12-29T21:21:14Z` |

*(Verified on Android via read-only GitHub API query; no local `cargo` toolchain exists on this Android host.)*

---

## 4. Build/Test Commands, Feature Flags & Platform Files

### Exact Build Commands (from repo scripts & CI)
- **CI tests:** `cargo test -p pengvin-apu`
- **CI check:** `cargo check -p pengvin-apu -p pengvin-linux -p pengvin-game -p pengvin-vk -p pengvin-gpu -p pengvin-hle`
- **Linux release (`install.sh:542`):** `cargo build --release --locked -p pengvin "${features[@]}" "${jobs[@]}"`
- **Windows release (`build-windows.ps1`):** `RUSTFLAGS="-C target-cpu=x86-64-v3"`, `CC/CXX_x86_64_pc_windows_msvc=clang-cl`, `cargo build --release --target x86_64-pc-windows-msvc -p pengvin`

### Cargo Feature Flags (Modified Core Crates)
- `pengvin-vk`: `diagnostics = ["frame-work", "pengvin-linux/diagnostics"]`, `frame-work = []`
- `pengvin-gpu`: `diagnostics = ["frame-work", "pengvin-linux/diagnostics", "pengvin-vk/diagnostics"]`, `frame-work = ["dep:serde_json", "pengvin-vk/frame-work"]`, `op-tally = ["pengvin-shader/op-tally"]`
- `pengvin-hle`: `diagnostics = ["pengvin-gpu/diagnostics", "pengvin-loader/diagnostics", "rico/diagnostics"]`
- `pengvin-linux`: `diagnostics = []`
- `pengvin-game`: `testing = []`
- `pengvin-apu`: zero external dependencies, no feature flags.

### Platform-Specific Files (`*_windows*`)
- **Total matching files:** 59 across `apps/` and `crates/` (e.g., `mem_windows.rs`, `cpu_windows.rs`, `futex_windows.rs`, `far_windows.rs`, `large_windows.rs`, `adapters_windows.rs`, `screen_windows.rs`, `mesa_windows.rs`).

### Ignored / Hardware- / Title-Dependent Tests (`40` total `#[ignore]` attributes)
- **Hardware / patched RADV / Vulkan required:**
  - `pengvin-gpu`: `kernels.rs:154`, `list/clear_tests.rs:116`, `list/shadow_tests.rs:53`
  - `pengvin-hle`: `modules/dstorage.rs:2885`
  - `pengvin-vk`: `vk/feed/tests.rs:978`, `vk/instructions.rs:{327,366,391,412,474}`, `vk/native_mix_tests.rs:240`, `vk/recode_diff_tests.rs` (9 tests), `vk/tests.rs:{24,422}`
- **Linux kernel `userfaultfd` required:**
  - `pengvin-linux`: `mem/dirty/tests.rs:{93,139,185,230}`
  - `pengvin-vk`: `vk/feed/watch.rs:{330,351}`
- **Retail title files required:**
  - `pengvin-game`: `constant_heap.rs:593`, `entity_lookup.rs:356`, `hooks/tests.rs:{53,111}`, `leg_ik_bound.rs:825`
  - `pengvin-gpu`: `d3d12x/shipped.rs:{948,1060}`
  - `pengvin-loader`: `tests/native_cxx_throw.rs:116`
- **Other host/asset dependencies:**
  - `pengvin-gui`: `locale.rs:525` (`writes translations/pengvin.pot`)
  - `pengvin-win32`: `crt.rs:1940` (`de_AT.UTF-8`), `float_sums.rs:283`
  - `apps/pengvin`: `setup/dlssnr/model.rs:330` (`reads NVIDIA's DLL`)

---

## 5. Graphics-Quality Integrity Check

- **Core-engine policies (`POCKETVIN_*`):** **zero** graphics-quality reductions introduced on `handheld/core-engine`; default `POCKETVIN_PROFILE=auto` remains OFF / baseline WingVIn `v0.1.22` behavior.
- **Explicit user-selectable preset:** `Preset::HandheldLow` (`graphics.preset = "handheld_low"`) was added by explicit user request as a manual opt-in preset below `Handheld`. It is never selected automatically (`default_preset()` is unchanged).

---

## 6. What Is Verified vs Unverified

| Claim | Status | Basis |
| --- | --- | --- |
| `pengvin-apu` unit tests pass (Linux + Windows) | Verified | CI run `53325913058` |
| 6 modified core crates + full `pengvin` app pass `cargo check` (Linux + Windows) | Verified | CI run `53325913058` |
| Windows telemetry snapshot tests pass (Windows; `skipped` on Linux) | Verified (snapshot/reset logic only) | CI run `53325913058` |
| 4 candidate `GFX11` shader builds compile to Vulkan 1.3 SPIR-V | Verified (compile-only) | CI run `53325913058` |
| `main..HEAD` makes zero graphics-quality reductions | Verified | `git diff` + path audit |
| Full `cargo test` on `pengvin-vk`/`pengvin-gpu`/`pengvin-hle`/`pengvin-linux`/`pengvin-game` | **Unverified** | Not run in CI |
| Full release binary build (`install.sh` / `build-windows.ps1`) | **Unverified** | Not run in CI |
| Runtime correctness / rendering / RDNA3 shader output | **Unverified** | Requires Steam Deck / ROG Ally Z1E |
| `POCKETVIN_DIAGNOSTICS=1` overhead, FPS, 1%/0.1% lows, power, bandwidth | **Unverified** | Requires Steam Deck / ROG Ally Z1E |
| `POCKETVIN_DISABLE_ARENA_COPIES=1`, `POCKETVIN_NO_SHADOW=1`, `POCKETVIN_UMA_COORDINATOR=1` | **Unverified** | Opt-in only; require proof & hardware tests |
