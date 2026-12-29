# Memory, Unified Memory (`um.rs`), Feed & Driver Architecture

This is the most critical subsystem for 16 GB AMD handheld APUs (Steam Deck & ROG Ally Z1 Extreme), where CPU and iGPU share one physical pool of LPDDR5.

---

## 1. Unified Memory Abstraction (`crates/pengvin-vk/src/um.rs` + `um/`)

`um.rs` (6,570 lines) maps console title virtual addresses (`SPACE`) so the CPU and GPU share one address space (`GPU VA == CPU VA`).

Submodules in `crates/pengvin-vk/src/um/`:
- `arena.rs` (417 lines) — keeps 3 hot heap slices in "card memory" (`CARD_CONSTANTS`, `CARD_SKINS`, `CARD_SCENE_TABLES`, **all `Always` ON**!). Uses AVX2 non-temporal streaming stores (`_mm256_stream_si256` + `_mm_sfence`):
  - `BYTES = 100 MiB`, `SKINS = 43.5 MiB`, `TABLES = 84.5 MiB`.
  - **APU audit note (NOT changed yet):** Switch descriptions literally state *"not in RAM read over PCIe"*. On an APU where "card memory" and system RAM are the **same physical LPDDR5**, copying those 100 MiB via streaming stores wastes memory capacity, CPU cycles, and bandwidth. Candidate for an A/B experiment on real Deck/Z1E hardware.
- `binds.rs`, `bind_stats.rs`, `dense.rs`, `pace.rs`, `swaps.rs`, `tests.rs` (plus `nvk.rs` — skip per project rules).

Key `um.rs` globals/APIs:
- `shared()` / `share_ram()` (`um.rs:313–319`): atomic `SHARED` flag for when the card reads/writes the title's own RAM directly.
- `card_memory_vk()` (`um.rs:1128`): checks CPU-visible `DEVICE_LOCAL | HOST_VISIBLE | HOST_COHERENT` heap size (ReBAR check on discrete cards; whole carve-out is visible on APUs).
- `Shadow` enum (`um/binds.rs`): `Shadow::Follows` (normal shadowed bind) vs `Shadow::Zero` (zeroed/no shadow copy).

---

## 2. Host Policy (`crates/pengvin-vk/src/vk/host.rs`)

- `Host::resolve()` (`host.rs:1430+`):
  - Registers `pengvin_apu::register_detected_apu(properties.device_type == ash::vk::PhysicalDeviceType::INTEGRATED_GPU)`.
  - Calls `PoolPolicy::resolve(provider_facts.shows_device_memory, ...)`.
- `PoolPolicy` (`host.rs:59–190`):
  - `UNIFIED` (desktop default): `64 MiB` block, `32 MiB` low water, `128 MiB` spare, `256 MiB` max spare, `drop_spares_under_pressure: false`.
  - `APU_UNIFIED` (PocketVIn, active on APUs unless `POCKETVIN_APU_UNIFIED_POOLS=0`): **`16 MiB` block, `8 MiB` low water, `32 MiB` spare, `64 MiB` max spare, `drop_spares_under_pressure: true`**.
- `SpillTypes::select()` (`host.rs:108–127`):
  - Default order: `host_visible_uncached` → `host_visible_cached` → `system_only`.
  - With opt-in **`POCKETVIN_HOST_CACHED_SPILL=1`**: flips to `host_visible_cached` first (avoids slow uncached CPU reads over LPDDR5 on APUs).
- `Rdna` enum (`host.rs:849`): `{ None, Rdna2, Rdna3, Rdna4 }` — `MenuFacts` (`host.rs:864`).

---

## 3. Dirty-Page Tracking & Feed Pipeline (`vk/feed.rs` + `vk/feed/*`)

### OS dirty tracking (`crates/pengvin-linux/src/`)
- **Linux (`mem/dirty.rs`, `mem/dirty/faults.rs`, `fault.rs`):**
  - Primary: **`userfaultfd` + `PAGEMAP_SCAN`**.
  - Fallback (for card driver pages or mappings `userfaultfd` refuses): **`mprotect` + `SIGSEGV`/`SIGBUS` write-fault handler**.
- **Windows (`mem_windows.rs`):**
  - Anonymous reservations: **`VirtualAlloc2(MEM_RESERVE | MEM_WRITE_WATCH)`** + `GetWriteWatch`.
  - Shared `Store` views (`GRAIN = 2 MiB`): **`MEM_RESERVE_PLACEHOLDER` + `MapViewOfFile3(MEM_REPLACE_PLACEHOLDER)` + `UnmapViewOfFile2`**.

### Feed submodules (`crates/pengvin-vk/src/vk/feed/`)
- `watch.rs` (428 lines): `Dirty` tracking state per reservation.
- `shadows.rs` (820 lines): `Shadows`, `BlockMeta` (16 pages/64 KiB block), `Leaf` pages, `FxHashMap`, `ShadowCursor`. Keeps a **shadow copy** of title pages in RAM so CPU writes can be diffed.
- `parallel.rs` (428 lines): `DiffJob`, `WorkerDiffOut`, `PatchJob` — runs page diffing and run-length extraction across `pengvin_linux::work_pool`.
- `card.rs` (602 lines): `Ring` + `VkCopies` staging ring that uploads changed runs to GPU memory.
- `feed.rs` (3,662 lines): coordinates `Whole`, `Handoff`, `Announced`, and `Changed { pool, offset, unwatched }` batches plus `reserve_direct()` / `send_direct()`.

### How `POCKETVIN_NO_SHADOW` works end-to-end (and its caveat)
- In Rust (`crates/pengvin-vk/src/vk/provider.rs:522`): sets `VK_UNIFIED_MEMORY_BIND_NO_SHADOW_BIT_PENGVIN` (`0x1`).
- In Linux RADV (`patches/mesa.patch:8914, 16680, 16712`): sets `const bool no_smem = !bos[i] || b->no_shadow;` and `alias->no_smem = entry->no_shadow;`, passed to `radv_amdgpu_um_mirrors_update_ex`.
- In Windows RADV (`patches/windows/mesa.patch:12182, 24780, 24812`): identical logic.
- **Important caveat:** Setting `POCKETVIN_NO_SHADOW=1` currently tells **RADV** to skip shadow mirrors — it does **not** yet bypass `vk/feed/shadows.rs` or `vk/feed/parallel.rs` CPU diffing on the Rust side. Both halves must be verified together on real hardware before flipping on by default.

---

## 4. Residency, Pager & Demand-Committed Heaps

- **`crates/pengvin-vk/src/residency.rs` (344 lines):**
  - `HeapBudget`, `reserve()`, `plain_reserve()`, `gtt_deficit()`, `gtt_ease()`, `displaced()`, `reclaim()`, `tight()`.
  - `SLIM_RESERVE` (`dev.gpu.slim_reserve`): originally `Nvk`-only; PocketVIn enables it for APUs (`< 15 GiB` → `total / 12` min `512 MiB`).
- **`crates/pengvin-vk/src/vk/context.rs:2719–2765`:**
  - `heap_budget(heap)`, `heap_budgets()` (single `VK_EXT_memory_budget` query for all 16 heaps), `residency(heap)`, `device_local_fits()`.
- **`crates/pengvin-gpu/src/pager_vram.rs` (1,803 lines):**
  - `BLOCK = 2 MiB`, `SLAB = 64 MiB`, `SPARE_BLOCKS = 32`, `FEW_BLOCKS = 8`.
  - `StockBudget::limit(idle, integrated)`: polls every **50 ms** on integrated GPUs (vs 250 ms discrete).
  - `SMALL_BLOCK_RESERVE`: originally `Nvk`-only; PocketVIn enables `FEW_BLOCKS = 8` on APUs (saves 48 MiB idle spare blocks).
- **`crates/pengvin-hle/src/start_heaps.rs` (189 lines):**
  - Title's 3 start heaps (`1,172`, `563`, `596 MiB` on Series X; up to **815 MiB never written**).
  - Originally `Nvk`-only; PocketVIn enables `on_demand()` on APUs (`2 MiB` piece commit on first allocation under `+0x1260` lock).
- **`crates/pengvin-hle/src/slot2.rs` + `apps/pengvin/src/settings/experiments.rs:216–226`:**
  - Pool 2 demand-commit (`64 MiB` chunks): **already auto-enabled** for integrated GPUs, Windows, and cards `<= 17 GiB`.

---

## 5. GPU Detection & Double-Counting Trap

- **Linux (`crates/pengvin-core/src/gpu.rs:67–77`):** `shares_ram(dir)` checks sysfs `mem_info_vram_total == mem_info_vis_vram_total && visible > bar`.
- **Windows (`crates/pengvin-core/src/gpu/adapters_windows.rs`):** `IDXGIAdapter3` `shared_memory()` (`NON_LOCAL`) and `card_memory()` (local segment).
- **Double-counting rule:** On UMA, `gpu_heap_usage`, process RSS, and `title_memory` can describe overlapping physical pages. Always bound budgets by the **minimum** reliable constraint (`pengvin_apu::MemoryCoordinator::compute_budget`), never by summing them.

---

## 6. Mesa / RADV Patch Notes (`patches/mesa.patch` & `patches/windows/mesa.patch`)

- **`VanGogh` (Steam Deck) DCC bug workaround (`patches/mesa.patch:83853`):**
  `On Navi23, VanGogh and Rembrandt (has_image_load_dcc_bug), hardware image_load*` — **must stay intact**.
- **`RADEON_FLAG_GTT_WC` (write-combined GTT):**
  - Linux lines `6031`, `8758`, `14500`, `17512`, `19518`, `19747`.
  - Windows lines `8753`, `11991`, `22600`, `25614`, `27624`, `27854`, `28944–28947`, `30213`, `30515`, `31401`.
  - Windows line `28947` already keeps GTT IBs cached (only VRAM IBs get `GTT_WC`). Unified backing BOs (`8758`/`11991`) are the main candidate for a future separate driver branch (must use a **unique 40-hex `-Dradv-build-id`**).
