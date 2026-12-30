# Milestone 12 — RDNA 2 / RDNA 3 Shader & GPU-Path Coverage Matrix

> Source-verified against `crates/pengvin-gpu/src/d3d12x/native/registry.rs` (`Rdna2`: **30**, `Rdna3`: **15**, `Rdna4`: **26** entries).
> **Compilation ≠ rendering validation.** Zero new shaders were registered at runtime.

## 1. Active on Both `Rdna2` and `Rdna3`
| Shader / Variant | `Rdna2` Entry | `Rdna3` Entry |
| --- | --- | --- |
| `cloud_density.comp` | `cloud_density_gfx103` | `cloud_density_gfx11` |
| `ray_bin_offsets.comp` | `ray_bin_offsets_gfx103` | `ray_bin_offsets_gfx12` |
| `radix_scatter.comp` | `radix_scatter_gfx103` | `radix_scatter` |
| `fluid_projection.comp` | `fluid_projection` | `fluid_projection` |
| `temporal_resolve.comp` | `temporal_resolve_gfx103` | `temporal_resolve_gfx11` |
| `ped_skinning.comp` | `ped_skinning_gfx103` | `ped_skinning_gfx11` |
| `ray_binning.comp` (+ mirrors) | `ray_binning_*_gfx103` | `ray_binning_*_gfx11` |
| `rigid_skinning_velocity.comp` | `rigid_skinning_velocity_gfx103` | `rigid_skinning_velocity_gfx11` |
| `terrain_material` | `terrain_material_gfx103` | `terrain_material` |
| `final_gather.comp` (+ transmission) | `final_gather_*_gfx103` | `final_gather_*_gfx11` |
| `irradiance_cache_shade_verify.comp` (`SHADE_VERIFY`) | `irradiance_cache_shade_verify_gfx103` | `irradiance_cache_shade_verify_gfx11` (`registry.rs:529`) |
| `foliage.frag` (+ animated) | `foliage_gfx103`, `animated_foliage_gfx103` | `foliage`, `animated_foliage` |

## 2. Missing on `Rdna3` (Present on `Rdna2`)

### Group A — Already Have `#ifdef PENGVIN_GFX11` Branches (Compile-Verified in CI `52680347730`)
| Shader / Variant | Defines Tested in CI | Linux CI | Windows CI | Runtime Blocker |
| --- | --- | --- | --- | --- |
| `primary_shade.comp` (`primary_shade_gfx11`) | `-DPENGVIN_GFX11` | `success` | `success` | Needs RDNA 3 image/output verification before registration |
| `irradiance_cache_shade_verify.comp` (`irradiance_cache_shade_gfx11`) | `-DPENGVIN_GFX11 -DIRRADIANCE_CACHE_SHADE` | `success` | `success` | Needs RDNA 3 image/output verification before registration |
| `vehicle.frag` (`vehicle_pixel` / `vehicle_nodeform_pixel`) | `-DPENGVIN_GFX11` (+ `-DPENGVIN_QUAD_MASK`) | `success` | `success` | **Paired `vehicle.mesh` lacks `PENGVIN_GFX11` (`g103=4, g11=0, g12=0`)** — verify pipeline pairing before registering! |

### Group B — Generic GLSL (Zero Arch `#ifdef`s, Unregistered on `Rdna3` — 6 Files)
`cascade.mesh`, `deferred_textured_terrain_normal_tint.mesh`, `prop_foliage_deferred.mesh`, `probe_shadow.comp`, `screen_probes.comp`, `probe_gather.comp`
*(Verify why omitted on `Rdna3` — untested or descriptor/format constraint — before adding to CI or registry.)*

### Group C — Require Actual `GFX11` Porting (4 Files)
`vehicle.mesh` (`g103=4, g11=0, g12=0`), `s13.comp` (`g103=1, g11=0, g12=0`), `deferred_textured_alpha_clip.mesh` (`g12=3`), `deferred_textured_alpha_clip.frag` (`g12=2`).

## 3. Shared `typed_buffer_gfx12.glsl` Check
- `final_gather.comp`, `ray_binning.comp`, `rigid_skinning_velocity.comp`, and `irradiance_cache_shade_verify_gfx11` all include `typed_buffer_gfx12.glsl` **without** `TYPED_BUFFER_GFX103` (matching `primary_shade.comp` and `irradiance_cache_shade_verify.comp`).
- `GFX10.3` (`Rdna2`) uses `#define TYPED_BUFFER_GFX103` where needed (`0x31000000u` format encoding vs `0x30000000u` on `GFX11`/`GFX12`).

## 4. Hardware Rendering Test Plan (Blocked on ROG Ally Z1E)
1. Register `primary_shade_gfx11` and `irradiance_cache_shade_gfx11` behind a dedicated opt-in flag (`POCKETVIN_RDNA3_NATIVE_SHADERS=1`).
2. Compare rendered frames and `pengvin-vk/tests/unchanged/amd-rdna3*.txt` against fallback.
3. Port/audit `vehicle.mesh` **before** enabling `vehicle.frag` for `Rdna3`.
4. Never remove `Rdna2` fallback paths or lower visual fidelity.
