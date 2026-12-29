//! Shared APU profile, UMA memory budget policy, and adaptive worker/power policy for PocketVIn.
//!
//! This crate intentionally has **no** dependencies on `pengvin-vk`, `pengvin-gpu`, or platform
//! driver handles so every higher-level crate can report facts and consume decisions without
//! introducing dependency cycles.

pub mod cpu;
pub mod memory;
pub mod profile;
pub mod telemetry;

pub use cpu::{WorkClass, WorkerBudget, compute_worker_budget};
pub use memory::{MemoryBudget, MemoryCoordinator, MemoryDecision, PressureLevel};
pub use profile::{ApuGeneration, HardwareProfile, Platform, ProfileMode};
pub use telemetry::{MemorySnapshot, PowerTelemetry, TelemetrySnapshot, WorkloadState};

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static FORCED_APU: AtomicBool = AtomicBool::new(false);
static DETECTED_APU: OnceLock<bool> = OnceLock::new();

/// Active `POCKETVIN_PROFILE` mode, read once on first access.
pub fn profile_mode() -> ProfileMode {
    static MODE: OnceLock<ProfileMode> = OnceLock::new();
    *MODE.get_or_init(ProfileMode::from_env)
}

/// Record whether the primary Vulkan/platform GPU is a unified-memory APU.
pub fn register_detected_apu(is_apu: bool) {
    let _ = DETECTED_APU.set(is_apu);
    if is_apu {
        FORCED_APU.store(true, Ordering::Relaxed);
    }
}

/// True when PocketVIn should apply APU/handheld policies on the current machine.
pub fn apu_active() -> bool {
    match profile_mode() {
        ProfileMode::Off => false,
        ProfileMode::Deck | ProfileMode::Z1e => true,
        ProfileMode::Auto => {
            DETECTED_APU.get().copied().unwrap_or_else(|| FORCED_APU.load(Ordering::Relaxed))
        }
    }
}

/// Parse an optional boolean environment toggle (`1/true/on/yes` vs `0/false/off/no`).
pub fn env_flag(name: &str) -> Option<bool> {
    let raw = std::env::var(name).ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

/// Whether `host.rs` should select the compact `APU_UNIFIED` pool policy (on by default for APUs).
pub fn use_compact_unified_pools() -> bool {
    env_flag("POCKETVIN_APU_UNIFIED_POOLS").unwrap_or_else(apu_active)
}

/// Whether `host.rs` should prefer `HOST_CACHED` spill memory on APUs (opt-in until hardware-verified).
pub fn prefer_host_cached_spill() -> bool {
    env_flag("POCKETVIN_HOST_CACHED_SPILL").unwrap_or(false)
}

/// Whether `provider.rs` should request `NO_SHADOW` direct-in-place bindings on APUs (opt-in until hardware-verified).
pub fn zero_copy_no_shadow() -> bool {
    env_flag("POCKETVIN_NO_SHADOW").unwrap_or(false)
}

/// Whether `pager_vram.rs` should keep 8 spare blocks instead of 32 on APUs (on by default for APUs).
pub fn small_block_reserve_default() -> bool {
    env_flag("POCKETVIN_SMALL_BLOCK_RESERVE").unwrap_or_else(apu_active)
}

/// Whether `pengvin-hle::start_heaps` should commit start heaps on demand on APUs (on by default for APUs).
pub fn start_heaps_on_demand_default() -> bool {
    env_flag("POCKETVIN_START_HEAPS_ON_DEMAND").unwrap_or_else(apu_active)
}

/// Whether `um/arena.rs` should skip copying `CARD_CONSTANTS`/`CARD_SKINS`/`CARD_SCENE_TABLES`
/// (100 MiB via streaming stores meant for discrete PCIe cards). Opt-in until hardware-verified.
pub fn disable_arena_copies() -> bool {
    env_flag("POCKETVIN_DISABLE_ARENA_COPIES").unwrap_or(false)
}

/// Optional override to test `PRESENT_BESIDE` on AMD/RADV (`POCKETVIN_PRESENT_BESIDE=1|0`).
pub fn present_beside_override() -> Option<bool> {
    env_flag("POCKETVIN_PRESENT_BESIDE")
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;
    const MIB: u64 = 1 << 20;

    fn deck_16gb() -> HardwareProfile {
        HardwareProfile {
            platform: Platform::Linux,
            generation: ApuGeneration::Rdna2,
            logical_cpus: 8,
            physical_cores: 4,
            l3_domains: 1,
            smt: true,
            total_ram_bytes: 16 * GIB,
            ram_available_bytes: 10 * GIB,
            unified_memory: true,
            memory_budget_supported: true,
        }
    }

    fn z1e_windows_16gb() -> HardwareProfile {
        HardwareProfile {
            platform: Platform::Windows,
            generation: ApuGeneration::Rdna3,
            logical_cpus: 16,
            physical_cores: 8,
            l3_domains: 1,
            smt: true,
            total_ram_bytes: 16 * GIB,
            ram_available_bytes: 7 * GIB,
            unified_memory: true,
            memory_budget_supported: true,
        }
    }

    fn handheld_24gb() -> HardwareProfile {
        HardwareProfile {
            platform: Platform::Windows,
            generation: ApuGeneration::Rdna3,
            logical_cpus: 16,
            physical_cores: 8,
            l3_domains: 1,
            smt: true,
            total_ram_bytes: 24 * GIB,
            ram_available_bytes: 15 * GIB,
            unified_memory: true,
            memory_budget_supported: true,
        }
    }

    fn desktop_32gb() -> HardwareProfile {
        HardwareProfile {
            platform: Platform::Linux,
            generation: ApuGeneration::Rdna2,
            logical_cpus: 12,
            physical_cores: 6,
            l3_domains: 1,
            smt: true,
            total_ram_bytes: 32 * GIB,
            ram_available_bytes: 24 * GIB,
            unified_memory: false,
            memory_budget_supported: true,
        }
    }

    #[test]
    fn profile_classification_and_margins() {
        let deck = deck_16gb();
        assert!(deck.is_apu(ProfileMode::Auto));
        assert!(deck.is_low_core_single_l3());
        assert!(deck.is_tight_memory());
        assert!(deck.base_safety_margin_bytes() < z1e_windows_16gb().base_safety_margin_bytes());

        let ally = z1e_windows_16gb();
        assert!(ally.is_apu(ProfileMode::Auto));
        assert!(!ally.is_apu(ProfileMode::Off));
        assert_eq!(ally.effective_generation(ProfileMode::Deck), ApuGeneration::Rdna2);
        assert_eq!(ally.effective_generation(ProfileMode::Z1e), ApuGeneration::Rdna3);

        let ally24 = handheld_24gb();
        assert!(!ally24.is_tight_memory());

        let pc = desktop_32gb();
        assert!(!pc.is_apu(ProfileMode::Auto));
        assert!(pc.is_apu(ProfileMode::Deck));
    }

    #[test]
    fn memory_coordinator_uses_min_ceiling_and_hysteresis() {
        let p = deck_16gb();
        let mut coord = MemoryCoordinator::new(2, 3);

        let calm = MemorySnapshot {
            physical_total: 16 * GIB,
            host_available: 6 * GIB,
            process_limit_remaining: Some(8 * GIB),
            gpu_heap_budget: Some(8 * GIB),
            gpu_heap_usage: Some(2 * GIB),
            streaming_cache_bytes: 256 * MIB,
            shader_cache_bytes: 128 * MIB,
            ..Default::default()
        };
        let d0 = coord.evaluate(&p, ProfileMode::Auto, &calm);
        assert_eq!(d0.pressure, PressureLevel::Normal);
        assert!(d0.allow_allocation);

        let tight = MemorySnapshot {
            host_available: 300 * MIB,
            gpu_heap_budget: Some(2 * GIB),
            gpu_heap_usage: Some(1900 * MIB),
            streaming_cache_bytes: 100 * MIB,
            shader_cache_bytes: 64 * MIB,
            ..calm
        };
        // First tight sample must NOT flip state (enter_samples = 2).
        let d1 = coord.evaluate(&p, ProfileMode::Auto, &tight);
        assert_eq!(d1.pressure, PressureLevel::Normal);
        // Second consecutive tight sample escalates.
        let d2 = coord.evaluate(&p, ProfileMode::Auto, &tight);
        assert!(d2.pressure >= PressureLevel::High);
        assert!(d2.defer_noncritical_work);

        // One calm sample must NOT drop back immediately (exit_samples = 3).
        let d3 = coord.evaluate(&p, ProfileMode::Auto, &calm);
        assert!(d3.pressure >= PressureLevel::High);
        let _ = coord.evaluate(&p, ProfileMode::Auto, &calm);
        let d5 = coord.evaluate(&p, ProfileMode::Auto, &calm);
        assert_eq!(d5.pressure, PressureLevel::Normal);
    }

    #[test]
    fn worker_and_dstorage_budgets_scale_for_handhelds() {
        let deck = deck_16gb();
        let wb = compute_worker_budget(
            &deck,
            ProfileMode::Auto,
            PressureLevel::Normal,
            &WorkloadState::default(),
            &PowerTelemetry::default(),
        );
        assert_eq!(wb.command_recording, 1);
        assert_eq!(wb.shader_compilation, 1);
        assert_eq!(wb.streaming, 1);
        assert_eq!(cpu::work_pool_cap(deck.physical_cores, true), 1);
        assert_eq!(cpu::work_pool_cap(8, true), 2);
        assert_eq!(cpu::work_pool_cap(8, false), 8);

        assert!(memory::dstorage_reserve_bytes(16 * GIB, true) < memory::dstorage_reserve_bytes(32 * GIB, false));
        assert_eq!(memory::dstorage_file_cache_floor_bytes(16 * GIB, true), 1024 * MIB);
        assert_eq!(memory::dstorage_file_cache_floor_bytes(32 * GIB, false), 2048 * MIB);
    }
}
