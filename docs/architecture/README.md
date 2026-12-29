# PocketVIn Architecture Knowledge Base

> Source-verified map of **PocketVIn** (forked from **WingVIn v0.1.19 @ `12f49f4`**, which itself follows **PengVIn** up to `d5df33ff`).
> Written so any AI assistant or human engineer can read these docs first and understand the codebase **without guessing or re-scanning 2,100 files**.
>
> **Scope rule:** AMD handheld APUs only (**Steam Deck**: Linux, Zen 2 4C/8T, RDNA 2 `gfx10.3`, 16 GB; **ROG Ally Z1 Extreme**: Windows 11 & Linux, Zen 4 8C/16T, RDNA 3 `gfx11`, 16 GB). NVIDIA/NVK/Nouveau/DLSS paths are intentionally excluded — see [`../../docs/PROJECT_RULES.md`](../PROJECT_RULES.md).

---

## Documentation Index

| Document | Covers |
| --- | --- |
| [MEMORY_AND_FEED.md](MEMORY_AND_FEED.md) | `um.rs`, `um/arena.rs`, `provider.rs`, `feed/*`, `host.rs`, `residency.rs`, `pager_vram.rs`, `start_heaps.rs`, `slot2.rs`, dirty-page tracking (Linux vs Windows), `mesa.patch` (`no_shadow`, `GTT_WC`, `VanGogh` DCC) |
| [CPU_SCHEDULING_AND_PACING.md](CPU_SCHEDULING_AND_PACING.md) | `topology.rs`, `work_pool.rs`, `spin_fixes.rs`, `async_job_pool.rs`, `job_workers.rs`, `fence_polls.rs`, `queue/sender.rs`, `pacing.rs`, `dstorage.rs::WORKERS`, `pengvin-apu` |
| [GPU_SHADERS_AND_REPLAY.md](GPU_SHADERS_AND_REPLAY.md) | `d3d12x/{backend,barriers,compiler,lean,object_store}.rs`, `list/work/replay.rs`, complete **48-shader RDNA 2/3 matrix**, `tests/unchanged/`, AMD-relevant `pengvin_core::switch!` table |
| [STREAMING_AND_DSTORAGE.md](STREAMING_AND_DSTORAGE.md) | `dstorage.rs` + all 11 submodules, `pool_sizes.rs`, `mips/` (17 files), `keeps()` bitmask, `PENGVIN_STREAM_TELL` telemetry |
| [DIAGNOSTICS.md](DIAGNOSTICS.md) | `POCKETVIN_DIAGNOSTICS=1` reference: interval vs cumulative vs gauge fields, units, `decoded_chunk_storage_*` precision, sampling caveats |

---

## End-to-End Execution Pipeline

```mermaid
flowchart LR
    Disk["Archive Files / NVMe"] --> DS["dstorage HLE<br/>8 workers, blocks/store/ahead"]
    DS --> UM["Title Virtual Memory<br/>um.rs + um/arena.rs + provider.rs"]
    UM --> Watch["Dirty-Page Watch<br/>Linux: userfaultfd/PAGEMAP_SCAN<br/>Win: MEM_WRITE_WATCH"]
    Watch --> Feed["CPU Page-Diff & Shadow Feed<br/>vk/feed/{parallel,shadows,card}.rs"]
    Title["Title Threads & Job Queues<br/>topology.rs + spin_fixes.rs"] --> Replay["D3D12x Replay<br/>list/work/replay.rs + barriers.rs"]
    Feed --> Replay
    Replay --> Native["Native Shader Registry<br/>30 RDNA2 / 15 RDNA3"]
    Replay --> Send["Queue Sender & Pacing<br/>queue/sender.rs + pacing.rs"]
    Native --> RADV["Mesa RADV<br/>Linux sys / Win vulkan_radeon.dll"]
    Send --> RADV
```

---

## Crate Layout (Relevant to AMD Handhelds)

| Crate | Role | Key Files |
| --- | --- | --- |
| `crates/pengvin-apu` | Zero-dep handheld profile, UMA budget coordinator w/ hysteresis, adaptive worker/spin/linger helpers | `profile.rs`, `memory.rs`, `cpu.rs`, `telemetry.rs`, `lib.rs` |
| `crates/pengvin-core` | Config, GPU discovery (`shares_ram()` Linux, `adapters_windows.rs` DXGI), switches (`switch.rs`), diagnostics/perf | `gpu.rs`, `gpu/adapters_windows.rs`, `switch.rs`, `diagnostics/perf.rs` |
| `crates/pengvin-linux` | OS abstraction for **both** Linux and Windows (`*_windows.rs`): memory, dirty tracking, futex/waits, CPU topology, threads, `work_pool` | `mem.rs`, `mem_windows.rs`, `mem/dirty.rs`, `cpu.rs`, `cpu_windows.rs`, `work_pool.rs`, `futex_windows.rs` |
| `crates/pengvin-loader` | Loads title binary, TLS (`TlsAlloc` on Windows), detours, SEH/signals, near stubs | `native_loader.rs`, `detour.rs`, `near.rs`, `title_tls.rs` |
| `crates/pengvin-win32` | Win32 API layer (threads, window, sync, audio, input, fs) | `thread.rs`, `window.rs`, `xaudio2.rs`, `xinput.rs` |
| `crates/pengvin-game` | Title-specific patches, pools, graphics presets (`Preset::Handheld`), mip residency, spin/contention fixes | `spin_fixes.rs`, `async_job_pool.rs`, `job_workers.rs`, `fence_polls.rs`, `pool_sizes.rs`, `graphics_settings.rs`, `mips/*` |
| `crates/pengvin-vk` | Vulkan context, host policy, unified memory (`um.rs`), feed, residency, topology, frame pacing | `um.rs`, `um/arena.rs`, `residency.rs`, `topology.rs`, `pacing.rs`, `vk/{host,context,provider,feed}.rs` |
| `crates/pengvin-gpu` | D3D12.X translation & replay, native GLSL/SPIR-V shaders, shader compiler, `lean.rs`, VRAM pager | `pager_vram.rs`, `d3d12x/{backend,barriers,compiler,lean,object_store}.rs`, `d3d12x/queue/sender.rs`, `d3d12x/native/registry.rs` |
| `crates/pengvin-hle` | Console API layer: DirectStorage, `xmem`, `start_heaps`, `slot2`, saves | `start_heaps.rs`, `slot2.rs`, `modules/dstorage.rs`, `modules/dstorage/*` |
| `apps/pengvin` | Launcher, CLI, benchmark/A/B matrix runner (`benchmark/matrix.rs`) | `benchmark/*`, `settings/experiments.rs`, `title.rs` |

### Platform Build Split
- **Linux (Steam Deck / Bazzite):** `./install.sh` — uses system/bundled patched RADV (`patches/mesa.patch`).
- **Windows 11 (ROG Ally Z1E):** `.\build-windows.ps1` + `patches/windows/mesa.patch` (Mesa 26.3.3 + MR 47299 WDDM2 winsys → portable `vulkan_radeon.dll`).
- **CI:** `.github/workflows/pocketvin-check.yml` runs `cargo test -p pengvin-apu` and `cargo check` across the 6 modified core crates on both `ubuntu-latest` and `windows-latest` with `RUSTFLAGS="-C target-cpu=x86-64-v3"`.

### Switch Semantics Trap (`pengvin-core/src/switch.rs`)
- `Host::Other` is **AMD RADV** (the default host in `Switch::new`).
- `Starts::Nvk`, `Starts::Nvidia`, and `Starts::NvidiaAndNvk` are **OFF** on AMD RADV by default — they are mostly Nouveau/NVIDIA workarounds, **not** accidentally-disabled AMD wins. Check every caller before changing any switch default.
