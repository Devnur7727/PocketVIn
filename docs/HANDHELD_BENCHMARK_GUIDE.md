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

### Baseline (default `POCKETVIN_PROFILE=auto` preserves WingVIn v0.1.19 behavior)
```sh
POCKETVIN_DIAGNOSTICS=1 PENGVIN_STREAM_TELL=1 <launch command>
```
See [DIAGNOSTICS.md](architecture/DIAGNOSTICS.md) for every emitted field (5 s interval vs cumulative vs gauge, units, and what each metric does **not** measure). Run one pass with `POCKETVIN_DIAGNOSTICS` unset too if checking sub-millisecond overhead.

### Opt-In Handheld Bundle (all bundle-safe tweaks together — test AFTER isolated flags!)
```sh
POCKETVIN_PROFILE=deck POCKETVIN_DIAGNOSTICS=1 PENGVIN_STREAM_TELL=1 <launch command>   # or z1e
```

### Individual Opt-In Flags (test ONE flag at a time!)
- `POCKETVIN_APU_UNIFIED_POOLS=1` — compact `16 MiB` unified pool / `32–64 MiB` spare (`host.rs`)
- `POCKETVIN_SMALL_BLOCK_RESERVE=1` — 8 spare blocks instead of 32 (`pager_vram.rs`)
- `POCKETVIN_SLIM_RESERVE=1` — slim reserve on `< 15 GiB` (`residency.rs`)
- `POCKETVIN_START_HEAPS_ON_DEMAND=1` — 2 MiB demand-commit for 3 start heaps (`start_heaps.rs`)
- `POCKETVIN_DSTORAGE_TUNING=1` — RAM-scaled `dstorage` reserve/floor + `keeps=4` (`dstorage/blocks.rs`)
- `POCKETVIN_UMA_COORDINATOR=1` — activate `MemoryCoordinator` high-pressure signal in `residency.rs`
- `POCKETVIN_TOPOLOGY_SHARE_CACHE=1` — cross-platform single-L3 `share_one_cache` (`topology.rs`)
- `POCKETVIN_WORK_POOL_TUNING=1` — cap `work_pool` workers & finish spins (`work_pool.rs`)
- `POCKETVIN_SPIN_TUNING=1` (or `POCKETVIN_CRITICAL_SPIN_CAP=64`) — lower lock spin cap (`spin_fixes.rs`)
- `POCKETVIN_SENDER_TUNING=1` — shorter `pengvin-send` linger ticks (`queue/sender.rs`)
- `POCKETVIN_PACING_TUNING=1` (or `POCKETVIN_SPIN_TAIL_NS=0`) — shorter pacing spin tail (`pacing.rs`)
- `POCKETVIN_COMPILER_PERMIT_CAP=1` — cap `heavy_permits()` to `1` during gameplay (`compiler.rs`)

### Always-Opt-In High-Risk Experiments (Mode A/B/C for shadow path)
1. **Zero-copy `NO_SHADOW` (Mode B — driver-side only; Rust `feed/` still tracks shadows!):**
   - Mode A (baseline): unset
   - Mode B (driver `no_smem` only): `POCKETVIN_NO_SHADOW=1`
   - Mode C (Rust bypass): **not implemented yet** — requires full visibility/readback proof first.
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
