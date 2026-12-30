# RDNA 2 / RDNA 3 Native Shader & Driver Audit (`PocketVIn`)

Verified directly against `crates/pengvin-gpu/src/d3d12x/native/registry.rs`, `patches/mesa.patch`, and `patches/windows/mesa.patch` at base `5431e8f` (WingVIn v0.1.19 @ `12f49f4`).

---

## 1. Native Shader Coverage Gap: RDNA 2 (30) vs RDNA 3 (15)

**Steam Deck (`Rdna2` / `gfx10.3`) already has 30 native hand-optimized shader entries.**
**ROG Ally Z1 Extreme (`Rdna3` / `gfx11`) currently has only 15.**

### Present on both `Rdna2` and `Rdna3`
- `cloud_density` (`_gfx103` / `_gfx11`)
- `ray_bin_offsets` (`_gfx103` / `_gfx12` covering `Rdna3`)
- `radix_scatter` (`_gfx103` / shared `Rdna3`/`Rdna4`)
- `fluid_projection` (shared)
- `temporal_resolve` (`_gfx103` / `_gfx11`)
- `ped_skinning` (`_gfx103` / `_gfx11`)
- `ray_binning` + `ray_binning_mirrors` (`_gfx103` / `_gfx11`)
- `rigid_skinning_velocity` (`_gfx103` / `_gfx11`)
- `terrain_material` (`_gfx103` / shared `Rdna3`/`Rdna4`)
- `final_gather` + `final_gather_transmission` (`_gfx103` / `_gfx11`)
- `irradiance_cache_shade_verify` (`_gfx103` / `_gfx11`)
- `foliage` + `animated_foliage` (`_gfx103` / shared `Rdna3`/`Rdna4`)

### Missing on `Rdna3` (15 entries — top GPU speedup backlog for Z1E)
1. `primary_shade_gfx103` *(highest priority — primary deferred shading pass; **`primary_shade.comp` already has `#ifdef PENGVIN_GFX11` branches at lines 2, 92, 135, 159, 242 — just not registered for `Rdna3` in `registry.rs:1869–1882`!**)*
2. `irradiance_cache_shade_gfx103` *(high — GI shading; **`irradiance_cache_shade_verify.comp` also already has `#ifdef PENGVIN_GFX11` branches at lines 116, 160, 184, 285, 295, 3876, 3891!**)*
3. `screen_probes_gfx103` *(high — lighting probes)*
4. `probe_shadow_gfx103` *(high — probe shadows)*
5. `deferred_textured_alpha_clip_mesh` + `deferred_textured_alpha_clip_pixel`
6. `deferred_textured_terrain_normal_tint_mesh`
7. `prop_foliage_deferred_mesh_gfx103`
8. `cascade` (`cascade.mesh`)
9. `vehicle_gfx103`, `vehicle_skin4_gfx103`, `vehicle_nodeform_gfx103`, `vehicle_pixel`, `vehicle_nodeform_pixel`
10. `s13_gfx103`

**Rule before porting:** Validate every ported `Rdna3` (`gfx11`) kernel against `crates/pengvin-vk/tests/unchanged/amd-rdna3.txt` and bit-accurate image comparisons on real Z1E hardware. Do **not** blindly re-add the `*_FAST` variants WingVIn removed until verifying upstream commit rationale (avoid regressions).

---

## 2. Driver / Winsys Findings (`patches/mesa.patch` & `patches/windows/mesa.patch`)

### `no_shadow` zero-copy alias support is **already implemented** on both OSes
- Linux (`patches/mesa.patch`): lines `8914`, `16522–16565`, `16680` (`const bool no_smem = !bos[i] || b->no_shadow;`), `16712` (`alias->no_smem = entry->no_shadow;`).
- Windows (`patches/windows/mesa.patch`): lines `12182`, `24622–24665`, `24780`, `24812`.
- Rust toggle wired in `PocketVIn`: **`POCKETVIN_NO_SHADOW=1`** (`crates/pengvin-vk/src/vk/provider.rs:522`). Keep opt-in until verified visually and stability-tested on both Deck and Z1E.

### `RADEON_FLAG_GTT_WC` (write-combined / uncached CPU reads)
- Linux (`patches/mesa.patch`): lines `6031`, `8758`, `14500`, `17512`, `19518`, `19747`.
- Windows (`patches/windows/mesa.patch`): lines `8753`, `11991`, `22600`, `25614`, `27624`, `27854`, `28944–28947`, `30213`, `30515`, `31401`.
- Note line `28947` in Windows patch already notes: *"only VRAM IBs get GTT_WC ... GTT IBs stay [cached]"*!
- Next driver experiment (on a separate branch with a **unique 40-hex `-Dradv-build-id`**): audit lines `8758`/`11991` (unified memory backing BOs) and test removing `GTT_WC` for CPU-read allocations on APUs.

### Steam Deck (`VanGogh`) DCC bug workaround is already in `mesa.patch`
- `patches/mesa.patch:83853`: `On Navi23, VanGogh and Rembrandt (has_image_load_dcc_bug), hardware image_load*` — keep this workaround intact; do **not** strip it when tuning DCC on APUs.

---

## 3. Environment Switches Added in `PocketVIn`

> **Canonical reference:** see [CONFIGURATION.md](CONFIGURATION.md). Under default `POCKETVIN_PROFILE=auto`, **all** experimental tuning switches remain **OFF** (upstream WingVIn v0.1.19 baseline).

| Variable | Default (`auto`) | Purpose |
| --- | --- | --- |
| `POCKETVIN_PROFILE` | `auto` | `auto` \| `deck` \| `z1e` \| `off` |
| `POCKETVIN_APU_UNIFIED_POOLS` | `off` (`on` under `deck`/`z1e`) | Compact `16 MiB` unified pool / `32–64 MiB` spare policy (`host.rs`) |
| `POCKETVIN_SMALL_BLOCK_RESERVE` | `off` (`on` under `deck`/`z1e`) | 8 spare blocks instead of 32 (`pager_vram.rs`) |
| `POCKETVIN_SLIM_RESERVE` | `off` (`on` under `deck`/`z1e`) | Slim card reserve on `< 15 GiB` (`residency.rs`) |
| `POCKETVIN_START_HEAPS_ON_DEMAND` | `off` (`on` under `deck`/`z1e`) | Commit start heaps in 2 MiB pieces on demand (`start_heaps.rs`) |
| `POCKETVIN_NO_SHADOW` | `off` (always opt-in) | Force Mesa `VK_UNIFIED_MEMORY_BIND_NO_SHADOW_BIT_PENGVIN` (`provider.rs`; does **not** disable Rust `feed/` shadows) |
| `POCKETVIN_HOST_CACHED_SPILL` | `off` (always opt-in) | Prefer `HOST_CACHED` over write-combined spill memory (`host.rs`) |
| `POCKETVIN_PRESENT_BESIDE` | driver default | Override `PRESENT_BESIDE` for A/B testing on AMD (`sender.rs`) |
| `POCKETVIN_CRITICAL_SPIN_CAP` | `1024` (`96` under `deck`/`z1e` spin tuning) | Lock spin cap before slow wait (`spin_fixes.rs`) |
| `POCKETVIN_SPIN_TAIL_NS` | `150_000` (`35_000` under `deck`/`z1e` pacing tuning) | Frame-pacing busy-spin tail (`pacing.rs`) |
