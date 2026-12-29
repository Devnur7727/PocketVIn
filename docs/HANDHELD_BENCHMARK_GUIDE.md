# PocketVIn Handheld A/B Benchmark Guide

Measure **before** keeping any change or flipping an opt-in experiment flag on **Steam Deck** or **ROG Ally Z1 Extreme**.

## 1. Lock the Test Environment
- **Steam Deck (SteamOS / Bazzite):** Lock TDP to **15 W** (and optionally test **10 W** for efficiency). Close background overlays.
- **ROG Ally Z1 Extreme (Windows 11):** Set UMA buffer to **6 GB** (avoid 4 GB thrashing and 8 GB CPU RAM starvation on 16 GB). Lock TDP to **15 W** and **25 W** in two separate passes. Keep OEM overlays closed.
- **Same route, same resolution, same graphics settings** for every run. Never compare different presets or temperatures.

## 2. Metrics to Record
Use PocketVIn's built-in harness (`apps/pengvin/src/benchmark/` + `PENGVIN_STREAM_TELL=1`):
- **Average FPS**, **1% low**, **0.1% low**
- **CPU frame time** vs **GPU busy time** (identifies which side is actually bottlenecked)
- **Peak RSS + GTT/VRAM + swap rate**
- **`dstorage` keep hit/miss + request wait/run µs** (`PENGVIN_STREAM_TELL=1`)
- **Sustained wattage & temperature**

## 3. Recommended A/B Test Matrix (One Flag at a Time)

### Baseline (upstream WingVIn behavior)
```sh
POCKETVIN_PROFILE=off PENGVIN_STREAM_TELL=1 <launch command>
```

### Default PocketVIn APU Profile
```sh
POCKETVIN_PROFILE=auto PENGVIN_STREAM_TELL=1 <launch command>
```
*(Enables compact `APU_UNIFIED` pools, `SMALL_BLOCK_RESERVE`, `start_heaps_on_demand`, RAM-scaled `dstorage` reserve + `keeps=4`, single-L3 `topology`, capped `work_pool`, lower lock spin cap, shorter `pengvin-send` linger, `35 µs` pacing spin tail, and gameplay compile cap.)*

### Individual Opt-In Experiments (test separately!)
1. **Zero-copy `NO_SHADOW` bindings** (verify visual correctness + stability first!):
   ```sh
   POCKETVIN_PROFILE=auto POCKETVIN_NO_SHADOW=1 <launch command>
   ```
2. **`HOST_CACHED` spill preference** (helps CPU-read LPDDR5 buffers on APUs):
   ```sh
   POCKETVIN_PROFILE=auto POCKETVIN_HOST_CACHED_SPILL=1 <launch command>
   ```
3. **`PRESENT_BESIDE` on AMD/RADV** (overlap CPU next-frame prep with present):
   ```sh
   POCKETVIN_PROFILE=auto POCKETVIN_PRESENT_BESIDE=1 <launch command>
   ```
4. **Spin-cap & pacing sweep**:
   ```sh
   POCKETVIN_CRITICAL_SPIN_CAP=64 POCKETVIN_SPIN_TAIL_NS=0 <launch command>
   ```
5. **Skip 100 MiB arena streaming-store copies** (designed for discrete PCIe cards — test on shared LPDDR5!):
   ```sh
   POCKETVIN_PROFILE=auto POCKETVIN_DISABLE_ARENA_COPIES=1 <launch command>
   ```
6. **Streaming keep & decoder count comparison** (`4` = default APU, `15` = desktop double-cache, `0` = zero cache; `PENGVIN_DSTORAGE_WORKERS` overrides thread count on 8C Z1E):
   ```sh
   PENGVIN_TEST_KEEPS=0 PENGVIN_DSTORAGE_WORKERS=3 PENGVIN_STREAM_TELL=1 <launch command>
   ```

## 4. Already Verified Active Automatically on APUs
- `experiments.slot2_demand` (`apps/pengvin/src/settings/experiments.rs:216–226`): automatically `true` for integrated GPUs, Windows, and cards `<= 17 GiB`.
- `pengvin-gpu/src/d3d12x/lean.rs`: `arena_lean` omits rare format-fallback code (~40% faster shader compiles).
- `patches/mesa.patch:83853`: Steam Deck (`VanGogh`) DCC bug workaround remains intact.
