//! Adaptive CPU worker budgets and shared-TDP spin/wait parameters for APUs.

use crate::memory::PressureLevel;
use crate::profile::{HardwareProfile, ProfileMode};
use crate::telemetry::{PowerTelemetry, WorkloadState};

/// Logical workload classes coordinated against a shared CPU/iGPU power budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkClass {
    TitleCritical,
    CommandRecording,
    ShaderCompilation,
    StreamingDecompression,
    MemoryMaintenance,
    Background,
}

/// Recommended active worker ceilings per subsystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerBudget {
    pub command_recording: u8,
    pub shader_compilation: u8,
    pub streaming: u8,
    pub memory_maintenance: u8,
    pub background: u8,
}

/// Compute adaptive worker counts without ever starving title-critical threads.
pub fn compute_worker_budget(
    profile: &HardwareProfile,
    mode: ProfileMode,
    pressure: PressureLevel,
    workload: &WorkloadState,
    power: &PowerTelemetry,
) -> WorkerBudget {
    let cores = profile.physical_cores.max(1) as u8;
    let apu = profile.is_apu(mode);
    let throttled = power.thermal_limited == Some(true) || power.power_limited == Some(true);

    let mut command_recording = if apu {
        if workload.gpu_waiting_for_work && cores >= 6 { 2 } else { 1 }
    } else {
        (cores / 2).clamp(2, 6)
    };

    let mut shader_compilation = if apu {
        if workload.shader_backlog >= 8 && !throttled && pressure == PressureLevel::Normal {
            (cores / 2).clamp(1, 2)
        } else {
            1
        }
    } else {
        (cores / 2).clamp(2, 8)
    };

    let mut streaming = if apu {
        if workload.streaming_backlog_bytes > 32 * (1 << 20)
            && workload.memory_bandwidth_pressure < 75
            && !throttled
        {
            (cores / 2).clamp(1, 2)
        } else {
            1
        }
    } else {
        (cores / 2).clamp(2, 4)
    };

    let memory_maintenance = if apu { 1 } else { 2.min(cores) };
    let background = if apu || throttled || pressure >= PressureLevel::High { 1 } else { 2.min(cores) };

    if throttled || pressure >= PressureLevel::High {
        shader_compilation = 1;
        streaming = 1;
        command_recording = command_recording.min(1);
    }

    WorkerBudget {
        command_recording,
        shader_compilation,
        streaming,
        memory_maintenance,
        background,
    }
}

/// Recommended `pengvin-linux::work_pool` thread cap (caller + background workers).
pub const fn work_pool_cap(physical_cores: u16, apu: bool) -> usize {
    if apu {
        if physical_cores <= 4 { 1 } else { 2 }
    } else {
        8
    }
}

/// Recommended `sysCriticalSectionToken::Lock` spin cap before slow wait.
/// Lower caps on shared-TDP APUs stop contended spins from starving iGPU boost headroom.
pub fn critical_spin_cap(apu: bool) -> u32 {
    if let Ok(raw) = std::env::var("POCKETVIN_CRITICAL_SPIN_CAP")
        && let Ok(val) = raw.trim().parse::<u32>()
    {
        return val.clamp(0, 4096);
    }
    if apu { 96 } else { 1024 }
}

/// Recommended `pengvin-send` linger tick counts `(idle, short, long)`.
pub const fn sender_linger_ticks(apu: bool) -> (u32, u32, u32) {
    if apu {
        (16_000, 2_000, 12_000)
    } else {
        (200_000, 20_000, 136_000)
    }
}

/// Recommended `pacing.rs` busy-spin tail before sleeping expires (nanoseconds).
pub fn pacing_spin_tail_ns(apu: bool) -> u64 {
    if let Ok(raw) = std::env::var("POCKETVIN_SPIN_TAIL_NS")
        && let Ok(val) = raw.trim().parse::<u64>()
    {
        return val.min(500_000);
    }
    if apu { 35_000 } else { 150_000 }
}

/// Recommended `Shared::finish()` spin count inside `pengvin-linux::work_pool`.
pub const fn work_pool_finish_spins(apu: bool) -> usize {
    if apu { 64 } else { 512 }
}
