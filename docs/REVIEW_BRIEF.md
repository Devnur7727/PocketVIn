# PocketVIn Technical Review Brief (Copy-Paste for Second-Opinion AI)

Please critically review our approach, architecture, code changes, and blind spots below. Be blunt — tell us what we're doing **right**, what we're doing **wrong**, what might cause regressions or waste effort, and what we should prioritize next.

---

## 1. Project Goal & Hardware Targets

- **Repository:** `https://github.com/Devnur7727/PocketVIn` (branch `handheld/core-engine`, latest pushed commit `cfbce8c`)
- **Base:** Forked from **WingVIn v0.1.19** (`12f49f4577ebb15386f9021e3c7775c4697507d4`, `GPL-3.0-or-later`), which itself ports **PengVIn** (`rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b`) to Windows while keeping Linux builds (`install.sh` + `build-windows.ps1` + `patches/windows/mesa.patch` → portable `vulkan_radeon.dll` from Mesa 26.3.3 + MR 47299 WDDM2 winsys).
- **Strict target scope (AMD handheld APUs ONLY):**
  - **Steam Deck:** Linux (SteamOS / Bazzite), Zen 2 **4C/8T** single L3 (4 MB), RDNA 2 (`gfx10.3`, 8 CUs), **16 GB** LPDDR5 shared UMA, 4–15 W shared TDP.
  - **ROG Ally Z1 Extreme:** Windows 11 & Linux (Bazzite / SteamOS), Zen 4 **8C/16T** single L3 (16 MB), RDNA 3 (`gfx11`, 12 CUs), **16 GB** LPDDR5 shared UMA, 9–30 W shared TDP.
  - Capability-based scaling also covers 24 GB / 32 GB AMD APUs.
- **Rules (`AGENTS.md` / `docs/PROJECT_RULES.md`):**
  1. **Zero graphics-setting downgrades** — optimize engine execution (CPU, RAM/UMA, storage/streaming, submission, pacing, native RDNA 2/3 shaders, driver memory).
  2. **Skip NVIDIA completely** (no time on NVIDIA/NVK/Nouveau/DLSS/`pengvin-nvml`; don't blindly delete coupled files like `dlssg.rs` which also contains `xefg/`, or `pengvin-nvml` embedded via `include_str!` from `apps/pengvin/src/setup/nvidia.rs`).
  3. **Read full call chains before editing** (learned the hard way on a ~700K-line codebase).
  4. **Opt-in env flags** for risky/unverified changes until tested on real Deck/Z1E hardware.
  5. **No guessed FPS numbers** — measure with `apps/pengvin/src/benchmark/` + `PENGVIN_STREAM_TELL=1`.

---

## 2. What We Actually Changed (Commits on `handheld/core-engine`)

| Commit | Files | Change | Default |
| --- | --- | --- | --- |
| `cf72043` | `crates/pengvin-apu/` (new, zero external deps, ~420 LOC) | `HardwareProfile`, `MemorySnapshot`, `MemoryCoordinator` (min-ceiling UMA budget w/ hysteresis), `WorkerBudget`, spin/linger/tail helpers, `POCKETVIN_*` env helpers + unit tests (16/24/32 GB Deck, Z1E, desktop). | Pure policy crate |
| `878c3eb` + `6298acc` | `host.rs`, `provider.rs`, `residency.rs`, `pager_vram.rs`, `start_heaps.rs`, `dstorage/{blocks,store}.rs`, `dstorage.rs` | 1. `PoolPolicy::APU_UNIFIED` (`16 MiB` block / `8 MiB` low water / `32–64 MiB` spare / `drop_spares_under_pressure: true`).<br>2. `SMALL_BLOCK_RESERVE` (`8` vs `32` blocks) + `SLIM_RESERVE` enabled on APUs.<br>3. `start_heaps_on_demand` enabled on APUs (2 MiB piece commit; up to ~815 MiB never written on Series X).<br>4. `dstorage` `reserve_bytes()` & `file_cache_floor_bytes()` scaled to total RAM (instead of fixed 3 GiB / 2 GiB), and `keeps()` defaults to `4` on APUs (incl. Linux & 4C Deck, not just Windows `>6` cores).<br>5. Opt-in `POCKETVIN_NO_SHADOW=1` (`provider.rs:522` sets `VK_UNIFIED_MEMORY_BIND_NO_SHADOW_BIT_PENGVIN`).<br>6. Opt-in `POCKETVIN_HOST_CACHED_SPILL=1` (`host.rs` `SpillTypes::select` tries `host_visible_cached` before `host_visible_uncached`). | 1–4: ON for APUs<br>5–6: **OFF (opt-in)** |
| `643aa81` | `topology.rs`, `work_pool.rs`, `spin_fixes.rs`, `sender.rs`, `pacing.rs`, `compiler.rs` | 1. Generalized `topology.rs::share_one_cache()` from Windows `>= 12` threads to **both OSes** when `apu_active()` (covers 4C/8T Deck & 8C/16T Z1E).<br>2. `work_pool.rs` capped to `1` (4C APU) / `2` (8C APU) threads; finish spins `512 → 64`.<br>3. `spin_fixes.rs` `CRITICAL_SPIN_CAP` `1024 → 96` on APUs (`POCKETVIN_CRITICAL_SPIN_CAP`).<br>4. `queue/sender.rs` linger ticks `(200k, 20k, 136k) → (16k, 2k, 12k)` on APUs + opt-in `POCKETVIN_PRESENT_BESIDE=1`.<br>5. `pacing.rs` spin tail `150 µs → 35 µs` on APUs (`POCKETVIN_SPIN_TAIL_NS`).<br>6. `compiler.rs` `heavy_permits()` capped to `1` on APUs. | ON for APUs (except `PRESENT_BESIDE`) |
| `4f750ae` | `crates/pengvin-vk/src/speed_log.rs` | Fixed upstream WingVIn v0.1.19 Linux compile error (`vk::own_driver::outside_card()` is `#[cfg(windows)]`). | Bug fix |
| `cfbce8c` | `pengvin-apu/src/lib.rs`, `um/arena.rs` | Opt-in `POCKETVIN_DISABLE_ARENA_COPIES=1` to skip copying 100 MiB of `CARD_CONSTANTS`/`CARD_SKINS`/`CARD_SCENE_TABLES` via AVX2 non-temporal streaming stores (*"not in RAM read over PCIe"*). | **OFF (opt-in)** |
| `49ad603` + `00736a5` | `AGENTS.md`, `docs/PROJECT_RULES.md`, `docs/architecture/*.md` | Source-verified architecture knowledge base (`MEMORY_AND_FEED`, `CPU_SCHEDULING_AND_PACING`, `GPU_SHADERS_AND_REPLAY`, `STREAMING_AND_DSTORAGE`) + rules. | Docs |

---

## 3. What We Audited & Intentionally Left Untouched

- **`dstorage.rs::DecodeLimit` (`lines 723–785`):** Already gives 4C Steam Deck `PerLane(2)` active decoders; `WORKERS = 8` is coupled to `STAGING / WORKERS` (`line 672`) and `lane.reads.get(WORKERS - 1)` (`line 1161`). Left untouched (`PENGVIN_DSTORAGE_WORKERS` override already exists).
- **`mips/pace.rs` & `mips/hold.rs`:** Already measure per-change ns cost and track a 60 s half-life memory surge window. Left untouched.
- **`experiments.slot2_demand`:** Already auto-enabled for integrated GPUs, Windows, and cards `<= 17 GiB`.
- **`d3d12x/lean.rs` (`arena_lean`):** Already saves ~40% driver compile time.
- **`patches/mesa.patch:83853`:** Contains the Steam Deck (`VanGogh`) `has_image_load_dcc_bug` workaround — kept intact.
- **Native shader gap (audited, NOT edited yet):** `registry.rs` has **30 `Rdna2`** entries vs **15 `Rdna3`** entries:
  - **3** missing `Rdna3` shaders already contain `#ifdef PENGVIN_GFX11` code (`primary_shade.comp`, `irradiance_cache_shade_verify.comp`, `vehicle.frag`).
  - **6** are generic GLSL with zero arch `#ifdef`s (`cascade.mesh`, `deferred_textured_terrain_normal_tint.mesh`, `prop_foliage_deferred.mesh`, `probe_shadow.comp`, `screen_probes.comp`, `probe_gather.comp`).
  - **4** need actual `gfx11` porting (`vehicle.mesh`, `s13.comp`, `deferred_textured_alpha_clip.{mesh,frag}`).
- **`patches/mesa.patch` `GTT_WC`:** Unified backing BOs still use `RADEON_FLAG_GTT_WC` on lines `8758`/`11991`; Windows line `28947` already keeps GTT IBs cached. Not changed yet (needs separate driver branch + unique 40-hex `-Dradv-build-id`).

---

## 4. Known Weaknesses / Open Risks (Be Harsh!)

1. **Zero real hardware testing yet:** All edits were made from Android using GitHub Actions for `cargo check` + `pengvin-apu` unit tests only.
2. **`POCKETVIN_NO_SHADOW=1` is only half-wired:** It sets `VK_UNIFIED_MEMORY_BIND_NO_SHADOW_BIT_PENGVIN` in `provider.rs` (confirmed wired to `alias->no_smem` in both Linux & Windows `mesa.patch`), **but** `vk/feed/{shadows,parallel}.rs` still tracks shadows & runs CPU page-diffing on the Rust side.
3. **`LazyLock` initialization order:** `work_pool.rs` and `dstorage/blocks.rs::keeps()` cache `pengvin_apu::apu_active()` inside `LazyLock`. If touched *before* Vulkan calls `register_detected_apu()`, `POCKETVIN_PROFILE=auto` could lock in `false` (only `POCKETVIN_PROFILE=deck|z1e` avoids that).
4. **Did we prematurely turn ON defaults (`APU_UNIFIED`, `SMALL_BLOCK_RESERVE`, `SLIM_RESERVE`, `start_heaps_on_demand`, `share_one_cache`, lower spin/linger caps) before benchmarking on real Steam Deck / Z1E?**
5. **What about `pengvin-apu::MemoryCoordinator`?** Right now the crate has the coordinator + unit tests, **but** `residency.rs` and `um.rs` don't call `MemoryCoordinator::evaluate()` yet — we only wired the static pool/reserve/heap/CPU helpers.
6. **Is `start_heaps_on_demand` / `SMALL_BLOCK_RESERVE` / `SLIM_RESERVE` safe on RADV (they were originally `Nvk`-only)?**
7. **Build/CI status:** Previous runs passed `pengvin-apu` unit tests + `cargo check` on the 6 modified core crates on **both** Linux (`4f750ae`) and Windows (`89d5f7c`). Latest push (`cfbce8c`, with `RUSTFLAGS="-C target-cpu=x86-64-v3"` fix) is currently running in CI (`52611795315`).

---

## 5. Specific Questions for Your Review

1. Which of our **default-ON** changes are genuinely safe wins vs risky guesses that should be reverted to opt-in until measured?
2. That `LazyLock` timing bug (`apu_active()` read before `Host::resolve()` calls `register_detected_apu()`): what's the cleanest architectural fix — probing sysfs/DXGI directly inside `pengvin-apu` on first call, or threading `HardwareProfile` explicitly?
3. For `POCKETVIN_NO_SHADOW` and true **zero-copy UMA** on AMD APUs, what exact invariants in `um.rs` + `vk/feed/{shadows,parallel}.rs` could break if we skip Rust-side shadow tracking too?
4. Should we register the **3 already-`GFX11`-guarded shaders** (`primary_shade.comp`, `irradiance_cache_shade_verify.comp`, `vehicle.frag`) on `Rdna3` right away behind a test flag, or audit why WingVIn/PengVIn left them off first?
5. Are we missing any **even bigger** core engine bottleneck for 16 GB Zen 2/4 + RDNA 2/3 APUs (e.g., `um.rs` migration pauses, `d3d12x/list/work/replay.rs`, `barriers.rs`, `GTT_WC`, swapchain/present)?
6. Overall verdict: **Are we on the right track, or making architectural mistakes we should fix right now before going further?**
