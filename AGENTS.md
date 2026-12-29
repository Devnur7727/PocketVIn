# AGENTS.md — PocketVIn

Always read and obey [docs/PROJECT_RULES.md](docs/PROJECT_RULES.md) and review [docs/architecture/README.md](docs/architecture/README.md) before modifying anything in this repository.

## Quick Rules Summary
1. **AMD handheld APUs ONLY:** Target **Steam Deck** (Linux, Zen 2 4C/8T, RDNA 2 `gfx10.3`, 16 GB) and **ROG Ally Z1 Extreme** (Windows 11 & Linux, Zen 4 8C/16T, RDNA 3 `gfx11`, 16 GB).
2. **Ignore NVIDIA completely:** Do not audit, optimize, fix, or spend time on NVIDIA / NVK / Nouveau / DLSS / `pengvin-nvml`. Do **not** blindly delete coupled files (`dlssg.rs` also hosts `xefg/`; `setup/nvidia.rs` embeds `pengvin-nvml`).
3. **Understand the full call chain BEFORE editing:** Map callers, locks, `cfg(...)` gates, and existing `pengvin_core::switch!` semantics repo-wide before touching any code.
4. **Opt-in flags for risky changes:** Keep `POCKETVIN_NO_SHADOW`, `POCKETVIN_HOST_CACHED_SPILL`, `POCKETVIN_PRESENT_BESIDE`, and driver (`mesa.patch`) experiments opt-in until verified on real Deck/Z1E hardware.
5. **No guessed FPS claims, no visual downgrades, no game/trademark names, no stored secrets.**
6. **Verify Linux + Windows builds** (`.github/workflows/pocketvin-check.yml`) for every code change.
