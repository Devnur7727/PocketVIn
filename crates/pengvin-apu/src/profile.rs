//! Hardware profile classification and user override parsing (`POCKETVIN_PROFILE`).

/// AMD APU graphics generation, mapped from `pengvin-vk`'s `Rdna` enum to avoid a dependency cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApuGeneration {
    #[default]
    Unknown,
    Rdna2,
    Rdna3,
    Rdna4,
}

/// Host operating system family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Windows,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// Policy mode selected via `POCKETVIN_PROFILE=auto|deck|z1e|off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProfileMode {
    #[default]
    Auto,
    Deck,
    Z1e,
    Off,
}

impl ProfileMode {
    pub fn from_env() -> Self {
        let Ok(raw) = std::env::var("POCKETVIN_PROFILE") else {
            return Self::Auto;
        };
        Self::parse(&raw)
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "0" | "false" | "desktop" => Self::Off,
            "deck" | "rdna2" => Self::Deck,
            "z1e" | "ally" | "rdna3" => Self::Z1e,
            _ => Self::Auto,
        }
    }
}

/// Capability-based description of the running CPU/iGPU/RAM system.
///
/// Always distinguish `total_ram_bytes` from `ram_available_bytes` — on shared-memory APUs,
/// OS overhead and background apps shrink usable headroom substantially.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareProfile {
    pub platform: Platform,
    pub generation: ApuGeneration,
    pub logical_cpus: u16,
    pub physical_cores: u16,
    pub l3_domains: u8,
    pub smt: bool,
    pub total_ram_bytes: u64,
    pub ram_available_bytes: u64,
    pub unified_memory: bool,
    pub memory_budget_supported: bool,
}

const GIB: u64 = 1 << 30;

impl Default for HardwareProfile {
    fn default() -> Self {
        Self {
            platform: Platform::current(),
            generation: ApuGeneration::Unknown,
            logical_cpus: 1,
            physical_cores: 1,
            l3_domains: 1,
            smt: false,
            total_ram_bytes: 0,
            ram_available_bytes: 0,
            unified_memory: false,
            memory_budget_supported: false,
        }
    }
}

impl HardwareProfile {
    /// True when the active profile treats the system as a shared-memory APU handheld.
    pub fn is_apu(&self, mode: ProfileMode) -> bool {
        match mode {
            ProfileMode::Off => false,
            ProfileMode::Deck | ProfileMode::Z1e => true,
            ProfileMode::Auto => self.unified_memory,
        }
    }

    /// True for single-L3 CPUs with at most 8 physical cores (e.g., 4C/8T Zen 2, 6C/12T, 8C/16T Zen 4).
    pub const fn is_low_core_single_l3(&self) -> bool {
        self.l3_domains == 1 && self.physical_cores <= 8
    }

    /// True when total system RAM is 20 GiB or less (covers 16 GB handhelds with OS carve-out).
    pub const fn is_tight_memory(&self) -> bool {
        self.total_ram_bytes > 0 && self.total_ram_bytes <= 20 * GIB
    }

    /// Conservative baseline OS + driver safety margin scaled to total system RAM and OS.
    pub const fn base_safety_margin_bytes(&self) -> u64 {
        let mib = 1u64 << 20;
        let os_floor = match self.platform {
            // Windows 11 typically idles higher than SteamOS/Bazzite.
            Platform::Windows => 1536 * mib,
            Platform::Linux => 1024 * mib,
        };
        if self.total_ram_bytes == 0 {
            return os_floor;
        }
        let share = self.total_ram_bytes / 12;
        if share > os_floor {
            let cap = 3072 * mib;
            if share < cap { share } else { cap }
        } else {
            os_floor
        }
    }

    /// Whether the active profile targets an RDNA 2 / RDNA 3 APU.
    pub fn effective_generation(&self, mode: ProfileMode) -> ApuGeneration {
        match mode {
            ProfileMode::Deck => ApuGeneration::Rdna2,
            ProfileMode::Z1e => ApuGeneration::Rdna3,
            ProfileMode::Auto | ProfileMode::Off => self.generation,
        }
    }
}
