# Tequila v2.0.0 Audit for PocketVIn (AMD Handhelds)

> Read-only source audit performed `2027-01-02` against `recompdev/tequila` tag `v2.0.0`
> (`415e0594132a6dd2e3f059bea0c0dfc1babaac51`, `3,296` commits / `1,364` files since `v1.1.0`)
> and PocketVIn `handheld/core-engine` (`20103fc`, CI `53166194045` double green).

---

## 1. Ported Opt-In (Strictly OFF by Default)

| Feature | Flag | Target / Notes |
| --- | --- | --- |
| Stale-job object guard (`stale_job.rs`, `c18b7bd1`) | `POCKETVIN_TITLE_OPT_STALE_JOB` | Hooks call `+0x27_EFAC` inside `+0x27_EFA9` (`extern "win64"`, `#[unsafe(naked)]`); validates `.rdata` == `(0x5F4_1000, 0x8A_0C0C)` and skips jobs whose vtable lies outside `.rdata`. Coexists with `spin_fixes.rs` (does not alter `+0x4B40` entry). |
| Script frame-rate cap (`script_rate.rs`, `c18b7bd1`) | `POCKETVIN_TITLE_OPT_SCRIPT_RATE` | Hooks call `+0x3E8_7E6E` → `+0x3EA_F5D0` (`extern "win64"`); caps script-reported FPS at `60` without affecting actual render FPS. |

*(Both fall back to `POCKETVIN_TITLE_OPT` when unset and remain `false` under `POCKETVIN_PROFILE=auto` and all handheld bundles.)*

---

## 2. Audited Follow-Ups (Not Blindly Ported)

| Area | Tequila `v2.0.0` Source | PocketVIn Current State & Recommendation |
| --- | --- | --- |
| **Water-texel scaling** (`8f4c2fee`, TR-340) | `d98ec8f21a943f44` (`CS_ExtractHeightAndVelXYZ`), `ee153b918d4ef2c9` (`CS_ExtractHeightAndVelXYZAndDivVel`), `92b4790eb4c29f6d` (`CS_ResolveHeightLookUps`) fix `cell_side * cells / texels` (near water maps are always `512` texels while cells are `128/256/512/1024`). | **Feasible hook point found, blocked on retail shader bytes:** `crates/pengvin-gpu/src/d3d12x/backend.rs:2420` already supports pre-translation RDNA ISA patching (see `native/temporal_resolve.rs::fix_low_gi`). However, Tequila keys on full **container** BLAKE3 hashes and inserts 8–16+ dwords mid-stream (`0x47c`, `0x484`, `0xa4`) via a branch relocator, whereas PocketVIn matches raw `code: &[u8]` + `ShaderOptions` metadata (`fluid_projection.rs`, `temporal_resolve.rs`). Do **not** port blindly: on a host with the retail shader pack, extract the 3 raw compute `code: &[u8]` SHA-256 fingerprints, verify free SGPR/VGPRs and branch relocation (or emit a clean tail detour like `temporal_resolve.rs`), gate behind an opt-in flag so default warmup stamps stay WingVIn-compatible, and validate water sim speed at `Low`/`Medium`/`HandheldLow`/`Ultra`. |
| **1 ms streamed-texture prep budget** (`tex_frame_budget.rs`) | Hooks `+0x4FD_231A` / `+0x4FD_22D0` (using frame tick `+0xA94_37AC`, cap `FULL = 8`). | PocketVIn **already hooks** `+0x4fd22d0` via `crates/pengvin-game/src/hooks/pager.rs:131` and tracks `tick: 0xA94_37AC` in `hooks/table.rs:303`. Do **not** bolt on a second hook; integrate an opt-in budget inside the existing pager walker only after Deck/Z1E frame-spike telemetry justifies it. |
| **LZ4 Fast-Stream Cache** (`4540fd1b`, `docs/notes/fast-stream-codecs.md`) | Stores LZ4-compressed textures (`~55–60%` of raw, `715 MB/s` 1-thread CPU unpack; measured on RTX 4080 + 24T host, taking `~1.1–1.4` threads at `1 GB/s`). | PocketVIn's `dstorage/store.rs` (`dev.decoded_store_gib`) already stores **uncompressed** decoded bytes on disk, avoiding CPU/TDP decode work completely. On a 4C Steam Deck Zen 2, LZ4 only makes sense as an opt-in SSD-space trade-off after measuring real streaming bandwidth. |
| **Suspended-thread stack unwinding** (`ccaf4252`, `stacks.rs`) | Copies stack before resuming thread to avoid loader-lock / mutual-suspend deadlocks; validates regs on Windows 10. | PocketVIn already guards `SuspendThread` against `malloc`/`free` locks in `crates/pengvin-win32/src/thread/midway.rs`. Worth comparing with Windows crash dumping only if Ally Z1E Windows 11 shows unwind hangs. |
| **AMD RDNA 2 RT shadow fixes & `RENDER_NEAR`** | `LARP_RDNA2_BENT_CONES`, `LARP_RDNA2_NIGHT_SHADOWS`, `LARP_PC_RENDER_NEAR` (`start.rs:184`). | Hold until physical Steam Deck / Z1E testing shows specific RDNA 2 RT artifacts or queue-layout stalls. |

---

## 3. Already Present or Skipped

- **Already in PocketVIn:** `VK_AMD_anti_lag` (`vk/anti_lag.rs`), `phone_exposure.rs`, `tree_handoff.rs`, `world_clear_sync.rs`, `hair_sun_shadow.rs`, `script_guard.rs`, `title_guards.rs`, `texture_records.rs`.
- **Skipped (out of scope / incompatible):** Liquid Glass UI, Mod Tool, DualSense packs, VIPT 0.4.2, DLSS 5 / FG 5x–6x, OptiScaler-F5, `LARP_PC_RENDER_PLACED`, `cardawake`, `tequila-ssa-decompiler` + `tools/ssa_diff_prover/` (DXIL/D3D12 only, not SPIR-V), `amd_ags_x64.dll`, and Wine/vkd3d-proton fixes.
