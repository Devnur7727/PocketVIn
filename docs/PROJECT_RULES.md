# PocketVIn Project Rules

> **Read this before making ANY code change in PocketVIn.**
> This is a ~700K-line codebase (`2,100+` files across `crates/`). Blind or piecemeal edits cause more damage than good.

---

## 1. Hardware & Platform Scope (AMD Handheld APUs Only)

- **Target hardware:**
  - **Steam Deck:** Linux (SteamOS / Bazzite), Zen 2 4C/8T single L3, RDNA 2 (`gfx10.3`), 16 GB LPDDR5 shared UMA.
  - **ROG Ally Z1 Extreme:** Windows 11 and Linux (Bazzite / SteamOS), Zen 4 8C/16T single L3, RDNA 3 (`gfx11`), 16 GB LPDDR5 shared UMA.
  - *(General capability-based scaling also handles 24 GB / 32 GB AMD APUs without hard-coded device hacks.)*
- **No NVIDIA work — ever:**
  - **Skip** NVIDIA, NVK, Nouveau, DLSS, DLSSG, NGX, and `pengvin-nvml` in audits, optimizations, tests, and PRs.
  - **Do NOT spend time fixing or tuning NVIDIA paths.**
  - **Do NOT delete NVIDIA files blindly** — some shared files (e.g., `crates/pengvin-vk/src/vk/dlssg.rs` also hosts `xefg/`, `apps/pengvin/src/setup/nvidia.rs` uses `include_str!` on `pengvin-nvml`) are coupled into shared code. Removal is allowed **only** in a dedicated cleanup PR after tracing every reference and verifying both Linux and Windows builds pass.
- **Keep original visuals:** Zero graphics-setting downgrades. Optimize *execution* (CPU, RAM/UMA, storage/streaming, submission, pacing, native RDNA 2/3 shaders, driver memory).

---

## 2. Read-Before-Edit Rule (Mandatory)

Before editing **any** subsystem in `PocketVIn`:
1. **Map the full call chain first** — callers, callees, locks, invariants, and `#[cfg(windows)]` / `#[cfg(target_os = "linux")]` gates.
2. **Search repo-wide** for all symbols/constants being changed (`grep` across `crates/`, `apps/`, `patches/`) so no hidden callers or upstream regressions surprise us later.
3. **Never touch a `pengvin_core::switch!` default or shader entry** until reading *why* it is currently gated that way (note: `Host::Other` is AMD RADV; `Nvk`/`Nvidia` switches are often Nouveau/proprietary workarounds, not accidentally-disabled AMD wins).
4. **Never combine unrelated subsystems in one edit/commit.** One subsystem per PR/commit so any regression can be bisected and reverted cleanly.

---

## 3. Safety & Honesty Rules

- **Opt-in flags for risky changes:** Any optimization that alters memory visibility, shadow/mirror tracking (`POCKETVIN_NO_SHADOW`), caching semantics (`POCKETVIN_HOST_CACHED_SPILL`), queue overlap (`POCKETVIN_PRESENT_BESIDE`), or driver flags (`GTT_WC`) **stays OFF by default** until verified visually and stability-tested on real Steam Deck and ROG Ally Z1E hardware.
- **Never touch `patches/mesa.patch` or `patches/windows/mesa.patch` lightly:**
  - Keep the Steam Deck (`VanGogh`) `has_image_load_dcc_bug` workaround intact.
  - Give **every** Windows driver rebuild a unique 40-hex `-Dradv-build-id` so shader caches never collide.
  - Keep driver changes on a separate branch/PR from Rust engine changes.
- **No guessed FPS claims:** Every performance claim must come from reproducible A/B runs using `apps/pengvin/src/benchmark/` + `docs/HANDHELD_BENCHMARK_GUIDE.md` (locked TDP, same route, same settings, reporting average / 1% / 0.1% lows + RSS + GTT/VRAM).
- **No game/trademark names** in our added docs, commits, PRs, or comments.
- **No hardcoded secrets/tokens** in `.git/config`, files, or commits.
- **Verify builds on both platforms** (`.github/workflows/pocketvin-check.yml`: Linux + Windows) after every code change.

---

## 4. Known Coupled NVIDIA Locations (Do NOT Blindly Delete)

- `crates/pengvin-vk/src/vk/dlssg.rs` & `dlssg/` — contains non-NVIDIA frame-gen code (`xefg/`, `rain.comp`, `edge_guard.comp`).
- `crates/pengvin-nvml/` — referenced via `include_str!` from `apps/pengvin/src/setup/nvidia.rs:51`.
- `patches/nvidia/` — standalone patch archive (safe to ignore; only delete in an isolated cleanup PR if desired).
- `crates/pengvin-core/src/gpu/nvidia.rs` — referenced by host/hardware identification helpers.

When we do decide to strip NVIDIA code later, do it in **one isolated, reference-checked PR** with both Linux and Windows builds passing.
