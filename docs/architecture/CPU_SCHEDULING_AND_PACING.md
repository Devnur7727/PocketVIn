# CPU Scheduling, Locks, Sender & Frame Pacing

Handheld AMD APUs run CPU and iGPU inside **one shared wattage envelope** (Steam Deck: 4–15 W, 4C/8T Zen 2, 4 MB L3; ROG Ally Z1E: 9–30 W, 8C/16T Zen 4, 16 MB L3). Every unnecessary busy-spin steals watts and boost headroom from the iGPU **on every frame**, not just during thermal throttling.

---

## 1. Thread Topology & Affinity (`crates/pengvin-vk/src/topology.rs`)

- Constants: `SIM_WORKERS = 8`, `RENDER_WORKERS = 5` (13 logical workers total).
- Existing `Plan` logic handles:
  - Multi-CCD / split L3 (`Why::Domains` or `split_small_caches` when `host.l3.len() >= 4`).
  - `share_one_cache()`: originally `#[cfg(windows)]` with `LEAST = 12` logical threads (covered Z1E 16T Windows only — missed Steam Deck 8T and all Linux).
  - **PocketVIn update:** generalized `share_one_cache()` to also run when `pengvin_apu::apu_active()` is true (single L3, both OSes, 4C/8T–8C/16T). Override: `PENGVIN_TEST_SPLIT=0`.
- **Rule:** Do not change thread affinity every frame — keep placement stable and adjust worker counts instead.

---

## 2. Shared Scan/Feed Worker Pool (`crates/pengvin-linux/src/work_pool.rs`)

- `MAX_THREADS = 8`, normally `available_parallelism() / 2`.
- `Shared::finish()` previously spun `512` iterations before `futex::wait`.
- **PocketVIn update:** caps active pool size to `pengvin_apu::cpu::work_pool_cap(physical_cores, apu)` (`1` on 4C Deck, `2` on 8C Z1E) and finish spins to `64` on APUs.
- **Timing caveat:** `POOL` is a `LazyLock` — if initialized before Vulkan registers `DETECTED_APU`, `POCKETVIN_PROFILE=deck|z1e` takes effect immediately whereas `auto` uses default until registered.

---

## 3. DirectStorage Worker Pool (`crates/pengvin-hle/src/modules/dstorage.rs`)

- `dstorage.rs:39` defines `const WORKERS: usize = 8;` (`WORKER_NICE = 10` for burst workers; worker 0 stays at default nice).
- **Verified call chain (`lines 723–785`):** `DecodeLimit::current()` already scales active decoders by physical cores:
  - `cores < 6` (4C Steam Deck): `PerLane(cores.div_ceil(2).clamp(2, 8))` = **`2` active decoders**.
  - `cores == 6`: `Ramping`.
  - `cores >= 7` (8C Z1E): `Moving` (scales with movement).
- Do **not** shrink `WORKERS` blindly (`STAGING / WORKERS` at `line 672` and `lane.reads.get(WORKERS - 1)` at `line 1161` depend on it). For A/B testing fewer threads on Z1E shared TDP, use the existing `PENGVIN_DSTORAGE_WORKERS=<n>` env override (`line 779`).

---

## 4. Title-Side Contention & Wait Fixes (`crates/pengvin-game/src/`)

| File | Role | APU Status |
| --- | --- | --- |
| `spin_fixes.rs` | 1. `sysCriticalSectionToken::Lock` (`+0x4B40`) TTAS + inline `pause` + cap. 2. 2048-slot MPMC pop (`+0x4D9_DA60`) `pause` on retry. 3. `g_frameheap` (`+0x3_1E30`) `div`-free bump allocator. | PocketVIn lowers spin cap from `1024` → `96` on APUs (`POCKETVIN_CRITICAL_SPIN_CAP`). |
| `async_job_pool.rs` | Overflow fallback for `0x764_A8F0` async job pool preventing priority-inversion `~664 ms` stall / `int3` trap. | Keep active. |
| `job_workers.rs` | Marks workers idle before both queue checks (`0x221_c381`), avoiding missed wakeups. | Keep active. |
| `fence_polls.rs` | Replaces title's `Sleep(0)` fence poll (`0x4fb0c22`) with blocking wait until card reaches fence. | Keep active. |

---

## 5. GPU Queue Sender (`crates/pengvin-gpu/src/d3d12x/queue/sender.rs`)

- Dedicated `pengvin-send` thread (`Class::Present`) drains `INBOX` and handles `Linger::{Next, Whole, Deep}` using `wait::watch(...)` + `futex::wait(...)` (Linux futex / Windows `WaitOnAddress` with 100 ns precision in `futex_windows.rs`).
- Desktop linger ticks: `(200_000, 20_000, 136_000)` (`idle`, `short`, `long`).
- **PocketVIn update:** APU linger ticks `(16_000, 2_000, 12_000)` so the sender sleeps promptly on shared-TDP devices.
- `PRESENT_BESIDE` (`dev.gpu.present_beside`): defaults to `NvidiaAndNvk` (off on AMD). PocketVIn exposes opt-in **`POCKETVIN_PRESENT_BESIDE=1|0`** for A/B testing on RADV.

---

## 6. Frame Pacing (`crates/pengvin-vk/src/pacing.rs`)

- `System::sleep_until(t)` sleeps until `t - tail_ns`, then busy-spins `std::hint::spin_loop()` until `t`.
- Desktop tail: `150_000 ns` (150 µs).
- **PocketVIn update:** APU tail `35_000 ns` (35 µs), overridable via `POCKETVIN_SPIN_TAIL_NS`.

---

## 7. `crates/pengvin-apu/` Policy Summary

Zero internal or external dependencies (`std` only) — safe for every crate to depend on without cycles:
- `profile.rs`: `ApuGeneration`, `Platform`, `ProfileMode`, `HardwareProfile`, `is_apu()`, `is_low_core_single_l3()`, `is_tight_memory()`, OS-scaled `base_safety_margin_bytes()`.
- `telemetry.rs`: immutable `MemorySnapshot`, `WorkloadState`, `PowerTelemetry`, `TelemetrySnapshot`.
- `memory.rs`: `MemoryCoordinator` (min-ceiling across host / cgroup / GPU heap budget + `enter_samples`/`exit_samples` hysteresis) + `dstorage_reserve_bytes()` / `dstorage_file_cache_floor_bytes()`.
- `cpu.rs`: `compute_worker_budget()`, `work_pool_cap()`, `work_pool_finish_spins()`, `critical_spin_cap()`, `sender_linger_ticks()`, `pacing_spin_tail_ns()`.
- `lib.rs`: global `register_detected_apu()`, `apu_active()`, `POCKETVIN_*` env helpers, and deterministic unit tests (16 GB Deck, 16 GB Z1E Windows, 24 GB handheld, 32 GB desktop).
