<p align="center">
  <img src="assets/pocketvin-logo.png" alt="PocketVIn" width="460">
</p>

<h1 align="center">PocketVIn</h1>

<p align="center">
  <strong>AMD Handheld APU Core-Engine Fork of WingVIn / PengVIn (Linux &amp; Windows)</strong>
</p>

<p align="center">
  <a href="https://github.com/Devnur7727/PocketVIn/actions/workflows/pocketvin-check.yml">
    <img src="https://github.com/Devnur7727/PocketVIn/actions/workflows/pocketvin-check.yml/badge.svg?branch=handheld/core-engine" alt="PocketVIn Check">
  </a>
  <img src="https://img.shields.io/badge/status-in%20development-orange" alt="Still in development">
  <img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="GPL-3.0-or-later">
</p>

> [!WARNING]
> **Still in active development — experimental & not yet tested on real handheld hardware.**
>
> All PocketVIn-specific tuning flags are **conservatively OFF by default** under `POCKETVIN_PROFILE=auto` so upstream WingVIn v0.1.19 behavior stays unchanged until each optimization is benchmarked on actual devices. No FPS claims are made before real hardware measurements.

---

## About & Transparency

**PocketVIn** is an experimental, open-source (`GPL-3.0-or-later`) fork of **[WingVIn](https://oak.radicle.garden/z3LpR11DDTA6XyYrPfBAXGt4DGCho)** (core synced through `v0.1.22` @ `a26a45f`, excluding vendored `mods/vise/` sources) and **[PengVIn](https://oak.radicle.garden/z2K8fticzSEZb5PF9YDFk2GHY3V3b)**.

- Contains **no title files or proprietary assets** — runs only a user-supplied dump.
- It is an **independent experimental fork**: please do **not** report PocketVIn issues to PengVIn or WingVIn maintainers.
- Focuses strictly on **core engine execution** (unified memory / zero-copy, cache/reserve budgets, single-L3 CPU & shared-TDP scheduling, frame pacing, submission, and native RDNA 2/3 shaders) **without lowering graphics settings**. (An optional manual preset, `graphics.preset = "handheld_low"`, is available only if you explicitly choose it.)

## Target Hardware (AMD Handheld APUs Only)

| Target | OS | CPU | iGPU | Memory |
| --- | --- | --- | --- | --- |
| **RDNA 2 handheld class** (e.g., Steam Deck) | Linux (SteamOS / Bazzite) | Zen 2, 4C/8T single L3 | RDNA 2 (`gfx10.3`) | 16 GB LPDDR5 UMA |
| **RDNA 3 handheld class** (e.g., ROG Ally Z1 Extreme) | Windows 11 & Linux (Bazzite / SteamOS) | Zen 4, 8C/16T single L3 | RDNA 3 (`gfx11`) | 16 GB LPDDR5 UMA |

Capability-based scaling also covers 24 GB / 32 GB AMD APUs. NVIDIA/NVK/Nouveau/DLSS paths are intentionally out of scope (see [docs/PROJECT_RULES.md](docs/PROJECT_RULES.md)).

## Current Status

- [x] `crates/pengvin-apu/` — zero-dep profile, explicit `DetectionState`, UMA `MemoryCoordinator` with hysteresis, `ProfileMode::Off` guard, adaptive worker/spin/linger helpers, and unit tests
- [x] Synced core with upstream **WingVIn v0.1.22 (`a26a45f`)** *(excluding vendored `mods/vise/` sources; only the 589-byte `mods/vise/icon.svg` is kept for `mod_builds.rs`)* — adds `ends_when_low()` fix for 16 GB Windows handhelds, `page_file_windows::grow_ahead(24 GiB)`, `16 MiB` Windows pager/pool pieces & `8 MiB` arena chunks, `footprint.rs::Entry::ask()` + `windows_room()` budget gate, `um/{allowance,resting,unread}.rs`, `spill_textures_on_budget` on Windows RADV, `pairs_shadows_off_the_title()`, smoother FSR/XeSS/Apex frame pacing, `fault_windows.rs` guard/in-page recovery, `broken_layers.rs` / ReShade fixes, updated Windows `mesa.patch`, and `pengvin-vk` Windows test fixes (auto-updater endpoints cleared so PocketVIn is never overwritten by stock WingVIn builds)
- [x] Zero-overhead `residency.rs::vram_low()` guard — skips coordinator `mem::available()` / `before_limit()` polling unless `POCKETVIN_UMA_COORDINATOR=1` or `POCKETVIN_DIAGNOSTICS=1`
- [x] Fixed RDNA generation detection for 4 handheld AMD PCI IDs (`0x163F` / `0x1435` → RDNA 2, `0x15C8` / `0x1901` → RDNA 3) + regression test covering all 9 `MenuFacts::handheld()` IDs
- [x] Optional explicit user-selectable `graphics.preset = "handheld_low"` (`Preset::HandheldLow`) — default preset unchanged
- [x] Independent opt-in switches for memory, DirectStorage, topology, worker pool, spin/linger/pacing, compiler permit cap, and lock-free diagnostics (`POCKETVIN_DIAGNOSTICS=1`, `ExtraDiagStats`)
- [x] Expanded CI workflow (`ubuntu-latest` + `windows-latest`) covering `pengvin-apu`, `dstorage::blocks::tests`, `handheld_low_tests`, core-crate `cargo check`, candidate `GFX11` shader builds, and Linux `card::tests` / `host::tests`
- [x] Upstream WingVIn v0.1.19 Linux compile fix (`speed_log.rs` `own_driver` cfg guard)
- [x] Source-verified architecture docs under [`docs/architecture/`](docs/architecture/README.md)
- [ ] Real handheld hardware benchmarking & promoting verified winners to default-ON
- [ ] Full Rust-side shadow/feed bypass proof for true zero-copy UMA
- [ ] Auditing & validating missing RDNA 3 (`gfx11`) native shader variants
- [ ] Driver-level `mesa.patch` `GTT_WC` vs cached GTT experiments (separate branch)

## Diagnostics & Opt-In Testing Flags

All experimental changes are **OFF** by default (`POCKETVIN_PROFILE=auto`). Start with diagnostics:

```sh
# 5-second aggregated vk/feed scan/copy/shadow counters (zero policy changes)
POCKETVIN_DIAGNOSTICS=1 PENGVIN_STREAM_TELL=1 <launch command>
```

See [docs/HANDHELD_BENCHMARK_GUIDE.md](docs/HANDHELD_BENCHMARK_GUIDE.md) for the complete single-flag A/B test matrix (`POCKETVIN_APU_UNIFIED_POOLS`, `POCKETVIN_SMALL_BLOCK_RESERVE`, `POCKETVIN_SLIM_RESERVE`, `POCKETVIN_START_HEAPS_ON_DEMAND`, `POCKETVIN_DSTORAGE_TUNING`, `POCKETVIN_UMA_COORDINATOR`, `POCKETVIN_TOPOLOGY_SHARE_CACHE`, `POCKETVIN_WORK_POOL_TUNING`, `POCKETVIN_SPIN_TUNING`, `POCKETVIN_SENDER_TUNING`, `POCKETVIN_PACING_TUNING`, `POCKETVIN_COMPILER_PERMIT_CAP`, `POCKETVIN_NO_SHADOW`, `POCKETVIN_HOST_CACHED_SPILL`, `POCKETVIN_DISABLE_ARENA_COPIES`, `POCKETVIN_PRESENT_BESIDE`).

## Build

**Windows:**
```powershell
.\build-windows.ps1
```
See [patches/windows/README.md](patches/windows/README.md) for building `vulkan_radeon.dll`.

**Linux:**
```sh
./install.sh
```

## Documentation

- [AGENTS.md](AGENTS.md) & [docs/PROJECT_RULES.md](docs/PROJECT_RULES.md) — strict engineering & scope rules
- [docs/BASELINE.md](docs/BASELINE.md) & [docs/ROADMAP_STATUS.md](docs/ROADMAP_STATUS.md) — current commit/CI baseline and M0–M18 milestone status
- [docs/CONFIGURATION.md](docs/CONFIGURATION.md) — complete `POCKETVIN_*` env-var & `handheld_low` preset reference
- [docs/architecture/README.md](docs/architecture/README.md) — full source-verified codebase map
- [docs/HANDHELD_ENGINE_PLAN.md](docs/HANDHELD_ENGINE_PLAN.md) — core engine optimization plan
- [docs/HANDHELD_BENCHMARK_GUIDE.md](docs/HANDHELD_BENCHMARK_GUIDE.md) — reproducible A/B testing guide
- [docs/RDNA3_AND_DRIVER_AUDIT.md](docs/RDNA3_AND_DRIVER_AUDIT.md) — RDNA 2 vs RDNA 3 shader & driver audit
- [docs/WINGVIN.md](docs/WINGVIN.md) — upstream WingVIn changes over PengVIn

## Branches

- **`handheld/core-engine`** *(default)* — active PocketVIn development (upstream core fixes synced through WingVIn `v0.1.22` @ `a26a45f`, excluding `mods/vise/` sources)
- **`main`** — clean imported base of upstream WingVIn v0.1.19 (`12f49f4577ebb15386f9021e3c7775c4697507d4`)

## Credits

Built on **WingVIn** (`maxwell_wingvin#3738` / `wingvindev`), **PengVIn**, and all upstream contributors:

- 2SHY
- AnitaNothahit
- Arisechikun
- Boobaloo
- Cadyx
- cbd
- cerealfordinner
- Class
- ClosetPie
- Communist Austin Ayers
- d@wgson
- Dazd
- deadkid14
- Dot
- ę
- eryk (larp)
- Exo
- FLOPPY
- Florens
- Freaknd
- Fufunatorious
- goldfishdev
- Hellbound
- HeroOfOlympus
- Hufflez
- igotinfected
- Keldix
- Kroete
- ligmaballs
- lobomfz
- LOCKhart
- luke was here :)
- Noranumi
- owlw
- P@bc
- post
- Raptorbk45
- Rollins
- sandhu-s
- Semog
- SenNerd
- Smimo
- tav5c
- umceko
- v.v
- Valak
- VC12
- volcie
- zocram
- k7Ysh5A41 (first Windows port of PengVIn)
