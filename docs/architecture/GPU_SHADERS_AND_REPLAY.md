# GPU Shaders, D3D12.X Replay & Engine Switches

---

## 1. D3D12.X Execution & Compilation (`crates/pengvin-gpu/src/d3d12x/`)

- `backend.rs`: attaches Vulkan 1.4 backend to single `VkContext`, enables `gfx11_native_buffers` when `host.unified_memory() && gfx11_native_on(host.gfx11_0())`.
- `list/commands.rs` (2,411 lines) and `list/plan.rs` (1,060 lines): the **live** command-list planning and Vulkan recording hot path.
- `list/work/replay.rs` (707 lines): **offline** frame-recording validator/replayer (`Frame::validate()`, `Frame::replay()`, `first_difference()`) — useful for regression checking, **not** the live per-frame replay loop.
- `barriers.rs` (2,809 lines): already performs `DirtyStages` barrier pruning (`prune`, `prune_image`, `prune_and_update`) and `enhanced_dependency`. Audit before assuming redundant barriers exist.
- `frame/` (`graph.rs` 88 KB, `fuse.rs` 40 KB, `schedule.rs` 26 KB, `ready.rs` 23 KB, `play.rs` 20 KB, `link.rs` 20 KB): automatic frame-graph/pass-fusion compiler. **Important:** `FRAME_COMPILER` (`frame/mod.rs:20`) defaults to `Never` and `frame::on()` requires `pengvin_core::gpu::nvidia::plan().is_some()`, so it is **currently inactive on AMD**.
- `queue/sender.rs` (234 lines): dedicated `pengvin-send` thread with `_rdtsc()` spin loops (`linger_ticks()` in `hand_and_present`, `hand_and_wait`, `doze`, `linger`, `run`). `PRESENT_BESIDE` defaults to `NvidiaAndNvk` (so AMD falls back to `hand_and_wait` unless `POCKETVIN_PRESENT_BESIDE=1` is tested). `take()` already uses `SmallVec<[Given; 8]>`.
- `compiler.rs`: background shader compilation & specialization.
  - `heavy_permits_for_ram()`: `<= 24 GiB` → `2` permits, `<= 40 GiB` → `4`, `> 40 GiB` → `8`.
  - **PocketVIn update:** `heavy_permits()` supports an opt-in cap of **`1`** via `POCKETVIN_COMPILER_PERMIT_CAP` (or `deck`/`z1e` bundle); remains baseline default under `POCKETVIN_PROFILE=auto`.
- `lean.rs` (`Target::arena_lean`): omits rare texel format fallback code (~40% faster driver compile time). Any program that actually hits a missing format logs it, recompiles with full software support, and persists it in `shaders/full-formats.bin`.
- `object_store.rs`: persistent compiled shader/PSO cache keyed by `(vendor_id, device_id, shader_binary_uuid, shader_binary_version, layout)`.
  - **Steam Deck opportunity:** Every Deck has identical silicon; caches matching the exact driver `build-id` can eliminate repeat compiles.
- Regression tests: `crates/pengvin-vk/tests/unchanged/` contains `amd-rdna2.txt`, `amd-rdna2-translated.txt`, `amd-rdna3.txt`, `amd-rdna3-translated.txt`, `amd-rdna4*.txt` — extend these whenever touching shader codegen or native kernels.

---

## 2. Complete Native Shader Audit (48 Shader Files in `d3d12x/`)

Verified directly against `crates/pengvin-gpu/src/d3d12x/native/registry.rs` (`Rdna2`: **30** entries vs `Rdna3`: **15** entries).

### Group A — Already have `#ifdef PENGVIN_GFX11` code, unregistered for `Rdna3` (paths under `crates/pengvin-gpu/src/d3d12x/`)
| File / Variant | `#ifdef` counts (`g103` / `g11` / `g12`) | Registry lines | Priority & Audit Notes |
| --- | --- | --- | --- |
| `primary_shade.comp` (`primary_shade_gfx11`) | `0` / **`5`** / `5` | `1869–1882` (`Rdna2`, `Rdna4` only) | **Highest.** Verified branches (`lines 2, 92, 135, 159, 242`): `SAMPLER_CUBE_WRAP = 0x00000000u` (vs `0x10000000u`), `SAMPLER_MAX_LOD = 0x00c00000u` (matches `GFX103`), `#include "typed_buffer_gfx12.glsl"` (matches other active `GFX11` shaders without `TYPED_BUFFER_GFX103`), `addRecord` subgroup-lane offset + `0x00016facu` descriptor word. Test behind a dedicated flag before enabling. |
| `irradiance_cache_shade_verify.comp` (`irradiance_cache_shade_gfx11`, `-DIRRADIANCE_CACHE_SHADE`) | `0` / **`7`** / `7` | `1851–1867` (`Rdna2`, `Rdna4` only for `compute::SHADE`) | **High.** Note: the `SHADE_VERIFY` variant (`irradiance_cache_shade_verify_gfx11`) **is already registered for `Rdna3`** at `registry.rs:529`. Only the `-DIRRADIANCE_CACHE_SHADE` (`compute::SHADE`) variant is missing. Same `GFX11` `SAMPLER_CUBE_WRAP`, `typed_buffer_gfx12.glsl` (no `TYPED_BUFFER_GFX103`), `fmt_store`, and `addRecord` logic (`lines 116, 160, 184, 285, 295, 3876, 3891`). |
| `vehicle.frag` (`vehicle_pixel` / `vehicle_nodeform_pixel`) | `0` / **`1`** / `1` | `132–162` (`Rdna2`, `Rdna4` only) | Medium (**caution:** paired `vehicle.mesh` still lacks `GFX11` — `g103=4, g11=0, g12=0`, also `Rdna2`/`Rdna4` only at lines `87–131`. Verify pipeline pairing before enabling). |

### Group B — Zero arch `#ifdef`s (generic GLSL, `Rdna2` registered, `Rdna3` missing — 6 files)
- `cascade.mesh`
- `deferred_textured_terrain_normal_tint.mesh`
- `prop_foliage_deferred.mesh`
- `probe_shadow.comp`
- `screen_probes.comp`
- `probe_gather.comp`

*(Verify why each is omitted on `Rdna3` before enabling — could be untested or a `gfx11` descriptor/format rule.)*

### Group C — Have arch-specific `#ifdef`s without `GFX11` (need actual porting — 4 files)
- `vehicle.mesh` (`g103=4`, `g11=0`, `g12=0`)
- `s13.comp` (`g103=1`, `g11=0`, `g12=0`)
- `deferred_textured_alpha_clip.mesh` (`g103=0`, `g11=0`, `g12=3`)
- `deferred_textured_alpha_clip.frag` (`g103=0`, `g11=0`, `g12=2`)

### Group D — Already active on both `Rdna2` and `Rdna3`
`cloud_density`, `ray_bin_offsets`, `radix_scatter`, `fluid_projection`, `temporal_resolve`, `ped_skinning`, `ray_binning` (+ `mirrors`), `rigid_skinning_velocity`, `terrain_material`, `final_gather` (+ `transmission`), `irradiance_cache_shade_verify`, `foliage` (+ `animated_foliage`).

*(Note: WingVIn removed several `*_FAST` variants compared to older PengVIn snapshots; do not re-add them without checking upstream rationale.)*

---

## 3. AMD-Relevant `pengvin_core::switch!` Audit

`Host::Other` is AMD RADV. Switches below default to `Nvk` / `Nvidia` / `NvidiaAndNvk` and are **OFF** on AMD unless explicitly changed. **Read every caller before changing any default.**

| Switch | Location | Default | PocketVIn Status |
| --- | --- | --- | --- |
| `SMALL_BLOCK_RESERVE` | `pager_vram.rs:41` | `Nvk` | Opt-in via `POCKETVIN_SMALL_BLOCK_RESERVE` (or `deck`/`z1e` bundle); **OFF** under `auto` |
| `SLIM_RESERVE` | `residency.rs:10` | `Nvk` | Opt-in via `POCKETVIN_SLIM_RESERVE` (or `deck`/`z1e` bundle); **OFF** under `auto` |
| `ON_DEMAND` (`start_heaps_on_demand`) | `start_heaps.rs:19` | `Nvk` | Opt-in via `POCKETVIN_START_HEAPS_ON_DEMAND` (or `deck`/`z1e` bundle); **OFF** under `auto` |
| `PRESENT_BESIDE` | `queue/sender.rs:12` | `NvidiaAndNvk` | Opt-in via `POCKETVIN_PRESENT_BESIDE=1` |
| `CARD_CONSTANTS`, `CARD_SKINS`, `CARD_SCENE_TABLES` | `um/arena.rs:39–44` | `Always` | **Audit target:** 100 MiB copied via streaming stores; test off on APUs |
| `GEOMETRY_STAYS` | `pager_vram.rs:53` | `WindowsNotNvidia` | Active on Z1E Windows (keeps 1/8 card for geometry) |
| `CARD_MATH`, `LONG_MESHES`, `LEAVES_FIRST`, `RECT_FILL`, `EARLY_DEPTH`, `LANE_FLOW`, `SHORT_PRESENT` | `d3d12x/backend.rs` | `Nvk` / `NvidiaAndNvk` | Unaudited — read callers before testing on AMD |
| `HEAP_PARTS`, `PATIENT_MOVES`, `QUEUED_MOVES`, `HELD_MOVES`, `FEW_STOPS`, `WRITTEN_ON_CARD`, `STREAMED_COPIES`, `JOINED_BINDS`, `WHOLE_BLOCKS` | `um.rs:72–109` | `Nvk` | Unaudited — mostly Nouveau VM-bind workarounds; do not blindly enable |

*(NVIDIA-only switches like `SHARED_LOADS`, `HALF_BY_BIT`, `SHORT_STORES`, `LANE`, `RECORDS_IN_RAM` are intentionally ignored per `PROJECT_RULES.md`.)*
