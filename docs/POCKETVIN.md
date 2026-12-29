# PocketVIn

**PocketVIn** is an experimental, open-source (`GPL-3.0-or-later`) fork of **WingVIn** (`rad:z3LpR11DDTA6XyYrPfBAXGt4DGCho`) and **PengVIn** (`rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b`), focused on **core engine optimizations for AMD handheld APUs**.

## Target Hardware
- **Steam Deck** (Linux / SteamOS / Bazzite — Zen 2 4C/8T single L3, RDNA 2 / `gfx10.3`, 16 GB LPDDR5 shared memory)
- **ROG Ally Z1 Extreme** (Windows 11 or Linux / Bazzite — Zen 4 8C/16T single L3, RDNA 3 / `gfx11`, 16 GB LPDDR5 shared memory)

## Scope & Transparency
- This repository contains **zero title files or proprietary assets**. It runs only a user-supplied dump.
- Changes target **how the engine executes** (unified-memory zero-copy, cache sizing, single-L3 CPU/TDP scheduling, submission/pacing overhead, and native RDNA 2/3 shaders) rather than lowering visual settings.
- Upstream `WingVIn` v0.1.19 (`12f49f4577ebb15386f9021e3c7775c4697507d4`) stays clean on `main` (remote `upstream`). All handheld work lives on `handheld/core-engine`.
- Please do **not** report PocketVIn-specific issues to PengVIn or WingVIn maintainers.

See [docs/HANDHELD_ENGINE_PLAN.md](HANDHELD_ENGINE_PLAN.md) for the verified file-by-file roadmap.
