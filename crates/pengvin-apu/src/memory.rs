//! UMA-aware memory budget calculation with hysteresis to prevent oscillation.

use crate::profile::{HardwareProfile, ProfileMode};
use crate::telemetry::MemorySnapshot;

const MIB: u64 = 1 << 20;

/// Coarse shared-memory pressure states ordered from relaxed to critical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum PressureLevel {
    #[default]
    Normal,
    Elevated,
    High,
    Critical,
}

/// Computed ceiling and reserves derived from one [`MemorySnapshot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryBudget {
    pub effective_ceiling: u64,
    pub usable_ceiling: u64,
    pub safety_margin: u64,
    pub reclaimable_cache: u64,
    pub upload_reserve: u64,
    pub streaming_reserve: u64,
}

/// Actionable allocation and reclamation guidance returned to memory/cache owners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryDecision {
    pub pressure: PressureLevel,
    pub budget: MemoryBudget,
    pub allow_allocation: bool,
    pub max_new_bytes: u64,
    pub reclaim_streaming_cache: u64,
    pub reclaim_shader_cache: u64,
    pub defer_noncritical_work: bool,
}

/// Hysteresis-guarded UMA memory coordinator.
///
/// Requires `enter_samples` consecutive worse readings before escalating pressure, and
/// `exit_samples` consecutive calmer readings before relaxing — avoiding migration ping-pong.
#[derive(Debug, Clone)]
pub struct MemoryCoordinator {
    level: PressureLevel,
    pending: PressureLevel,
    streak: u8,
    enter_samples: u8,
    exit_samples: u8,
}

impl Default for MemoryCoordinator {
    fn default() -> Self {
        Self::new(2, 4)
    }
}

impl MemoryCoordinator {
    pub const fn new(enter_samples: u8, exit_samples: u8) -> Self {
        Self {
            level: PressureLevel::Normal,
            pending: PressureLevel::Normal,
            streak: 0,
            enter_samples: if enter_samples == 0 { 1 } else { enter_samples },
            exit_samples: if exit_samples == 0 { 1 } else { exit_samples },
        }
    }

    pub const fn pressure(&self) -> PressureLevel {
        self.level
    }

    /// Evaluate the minimum reliable ceiling across host availability, cgroup/process limit,
    /// and GPU heap budget (never double-counting overlapping UMA pools).
    pub fn compute_budget(profile: &HardwareProfile, snap: &MemorySnapshot) -> MemoryBudget {
        let safety_margin = profile.base_safety_margin_bytes();
        let reclaimable_cache = snap.streaming_cache_bytes.saturating_add(snap.shader_cache_bytes / 2);

        // Start from host-available + reclaimable caches, then clamp by cgroup/process limit
        // and any reported GPU heap budget headroom.
        let mut effective_ceiling = snap.host_available.saturating_add(reclaimable_cache);
        if let Some(remaining) = snap.process_limit_remaining {
            effective_ceiling = effective_ceiling.min(remaining.saturating_add(reclaimable_cache));
        }
        if let (Some(budget), Some(used)) = (snap.gpu_heap_budget, snap.gpu_heap_usage) {
            let gpu_headroom = budget.saturating_sub(used);
            if budget > 0 {
                // Only clamp when GPU heap budget reports a genuinely tighter ceiling.
                effective_ceiling = effective_ceiling.min(gpu_headroom.saturating_add(reclaimable_cache));
            }
        }

        let usable_ceiling = effective_ceiling.saturating_sub(safety_margin);
        let upload_reserve = (safety_margin / 4).clamp(64 * MIB, 256 * MIB);
        let streaming_reserve = if profile.is_tight_memory() {
            0
        } else {
            (safety_margin / 4).min(256 * MIB)
        };

        MemoryBudget {
            effective_ceiling,
            usable_ceiling,
            safety_margin,
            reclaimable_cache,
            upload_reserve,
            streaming_reserve,
        }
    }

    fn classify(profile: &HardwareProfile, budget: &MemoryBudget) -> PressureLevel {
        let margin = budget.safety_margin.max(256 * MIB);
        let usable = budget.usable_ceiling;
        if usable == 0 {
            return PressureLevel::Critical;
        }
        if usable < margin / 2 || (profile.is_tight_memory() && usable < 512 * MIB) {
            return PressureLevel::High;
        }
        if usable < margin {
            return PressureLevel::Elevated;
        }
        PressureLevel::Normal
    }

    /// Update hysteresis state from a fresh snapshot and return policy guidance.
    pub fn evaluate(
        &mut self,
        profile: &HardwareProfile,
        mode: ProfileMode,
        snap: &MemorySnapshot,
    ) -> MemoryDecision {
        let budget = Self::compute_budget(profile, snap);
        let raw = if mode != ProfileMode::Off && (profile.is_apu(mode) || profile.is_tight_memory()) {
            Self::classify(profile, &budget)
        } else {
            PressureLevel::Normal
        };

        if raw == self.level {
            self.pending = raw;
            self.streak = 0;
        } else {
            if self.pending == raw {
                self.streak = self.streak.saturating_add(1);
            } else {
                self.pending = raw;
                self.streak = 1;
            }
            let needed = if raw > self.level {
                self.enter_samples
            } else {
                self.exit_samples
            };
            if self.streak >= needed {
                self.level = raw;
                self.streak = 0;
            }
        }

        let (allow_allocation, max_new_bytes, reclaim_streaming, reclaim_shader, defer) =
            match self.level {
                PressureLevel::Normal => (true, budget.usable_ceiling, 0, 0, false),
                PressureLevel::Elevated => (
                    true,
                    budget.usable_ceiling.saturating_sub(budget.upload_reserve),
                    snap.streaming_cache_bytes / 2,
                    0,
                    false,
                ),
                PressureLevel::High => (
                    budget.usable_ceiling >= budget.upload_reserve,
                    budget.usable_ceiling / 2,
                    snap.streaming_cache_bytes,
                    snap.shader_cache_bytes / 4,
                    true,
                ),
                PressureLevel::Critical => (
                    false,
                    0,
                    snap.streaming_cache_bytes,
                    snap.shader_cache_bytes / 2,
                    true,
                ),
            };

        MemoryDecision {
            pressure: self.level,
            budget,
            allow_allocation,
            max_new_bytes,
            reclaim_streaming_cache: reclaim_streaming,
            reclaim_shader_cache: reclaim_shader,
            defer_noncritical_work: defer,
        }
    }
}

/// Recommended `dstorage` reserve floor in bytes scaled to total system RAM.
/// Avoids holding a hard-coded 3 GiB reserve on 16 GB devices while keeping headroom on 32 GB+.
pub const fn dstorage_reserve_bytes(total_ram_bytes: u64, apu: bool) -> u64 {
    let mib = 1u64 << 20;
    if total_ram_bytes == 0 {
        return if apu { 1536 * mib } else { 3072 * mib };
    }
    if apu || total_ram_bytes <= 20 * (1u64 << 30) {
        let eighth = total_ram_bytes / 8;
        let min = 1024 * mib;
        let max = 2048 * mib;
        if eighth < min {
            min
        } else if eighth > max {
            max
        } else {
            eighth
        }
    } else {
        3072 * mib
    }
}

/// Recommended `dstorage` file-cache floor in bytes scaled to total system RAM.
pub const fn dstorage_file_cache_floor_bytes(total_ram_bytes: u64, apu: bool) -> u64 {
    let mib = 1u64 << 20;
    if apu || (total_ram_bytes > 0 && total_ram_bytes <= 20 * (1u64 << 30)) {
        1024 * mib
    } else {
        2048 * mib
    }
}
