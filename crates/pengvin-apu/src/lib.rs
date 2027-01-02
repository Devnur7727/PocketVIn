//! Shared APU profile, UMA memory budget policy, and adaptive worker/power policy for PocketVIn.
//!
//! This crate intentionally has **no** dependencies on `pengvin-vk`, `pengvin-gpu`, or platform
//! driver handles so every higher-level crate can report facts and consume decisions without
//! introducing dependency cycles.
//!
//! # Conservative default policy
//! Unverified tuning changes remain **OFF** under the default `POCKETVIN_PROFILE=auto` mode so
//! upstream WingVIn v0.1.19 behavior is preserved as the baseline until each optimization is
//! verified on real Steam Deck / ROG Ally Z1 Extreme hardware. Enable either:
//! - a bundle (`POCKETVIN_PROFILE=deck` or `POCKETVIN_PROFILE=z1e`), or
//! - individual per-feature `POCKETVIN_*` environment switches for isolated A/B tests.

pub mod cpu;
pub mod memory;
pub mod profile;
pub mod telemetry;

pub use cpu::{WorkClass, WorkerBudget, compute_worker_budget};
pub use memory::{MemoryBudget, MemoryCoordinator, MemoryDecision, PressureLevel};
pub use profile::{ApuGeneration, HardwareProfile, Platform, ProfileMode};
pub use telemetry::{MemorySnapshot, PowerTelemetry, TelemetrySnapshot, WorkloadState};

use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static DECODED_LIVE_BYTES: AtomicU64 = AtomicU64::new(0);
static DECODED_ALLOCATED_LIVE_BYTES: AtomicU64 = AtomicU64::new(0);

/// Atomically add live populated decoded payload bytes (`DecodedShard::payload_bytes`).
/// Using a single atomic add/sub prevents stale-overwrite races between concurrent shards,
/// and excludes unfaulted chunk capacity, `HashMap`, keys, and allocator overhead.
pub fn add_decoded_payload_live(bytes: u64) {
    if bytes != 0 {
        DECODED_LIVE_BYTES.fetch_add(bytes, AtomicOrdering::Release);
    }
}

/// Atomically subtract reclaimed populated decoded payload bytes (saturating at 0).
pub fn sub_decoded_payload_live(bytes: u64) {
    if bytes != 0 {
        let _ = DECODED_LIVE_BYTES.fetch_update(
            AtomicOrdering::Release,
            AtomicOrdering::Acquire,
            |cur| Some(cur.saturating_sub(bytes)),
        );
    }
}

/// Read live populated decoded payload bytes published by `dstorage/blocks.rs`.
pub fn decoded_chunk_storage_live_bytes() -> u64 {
    DECODED_LIVE_BYTES.load(AtomicOrdering::Acquire)
}

/// Atomically add allocated decoded-chunk `Vec::capacity()` bytes (`DecodedShard::allocated_bytes`).
/// Tracks the backing capacity reserved for chunks (upper bound on reclaimable chunk memory;
/// excludes `HashMap`, keys, and allocator metadata).
pub fn add_decoded_allocated_live(bytes: u64) {
    if bytes != 0 {
        DECODED_ALLOCATED_LIVE_BYTES.fetch_add(bytes, AtomicOrdering::Release);
    }
}

/// Atomically subtract dropped decoded-chunk `Vec::capacity()` bytes (saturating at 0).
pub fn sub_decoded_allocated_live(bytes: u64) {
    if bytes != 0 {
        let _ = DECODED_ALLOCATED_LIVE_BYTES.fetch_update(
            AtomicOrdering::Release,
            AtomicOrdering::Acquire,
            |cur| Some(cur.saturating_sub(bytes)),
        );
    }
}

/// Read allocated decoded-chunk capacity bytes published by `dstorage/blocks.rs`.
pub fn decoded_allocated_live_bytes() -> u64 {
    DECODED_ALLOCATED_LIVE_BYTES.load(AtomicOrdering::Acquire)
}

// Lock-free opt-in telemetry counters (zero work when `POCKETVIN_DIAGNOSTICS=0`).
static PAGER_COPY_FENCED_BYTES: AtomicU64 = AtomicU64::new(0);
static PAGER_PLACE_CALLS: AtomicU64 = AtomicU64::new(0);
static PAGER_UNBIND_CALLS: AtomicU64 = AtomicU64::new(0);
static READBACK_LINEAR_BYTES: AtomicU64 = AtomicU64::new(0);
static RESIDENCY_SETTLE_NS: AtomicU64 = AtomicU64::new(0);
static RESIDENCY_SETTLE_CALLS: AtomicU64 = AtomicU64::new(0);

/// Cumulative lock-free counters for pager, readback, and `settle_residency()` timing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExtraDiagStats {
    pub pager_copy_fenced_bytes: u64,
    pub pager_place_calls: u64,
    pub pager_unbind_calls: u64,
    pub readback_linear_bytes: u64,
    pub residency_settle_ns: u64,
    pub residency_settle_calls: u64,
}

pub fn record_pager_copy_fenced(bytes: u64) {
    if diagnostics_enabled() && bytes != 0 {
        PAGER_COPY_FENCED_BYTES.fetch_add(bytes, AtomicOrdering::Relaxed);
    }
}

pub fn record_pager_place() {
    if diagnostics_enabled() {
        PAGER_PLACE_CALLS.fetch_add(1, AtomicOrdering::Relaxed);
    }
}

pub fn record_pager_unbind() {
    if diagnostics_enabled() {
        PAGER_UNBIND_CALLS.fetch_add(1, AtomicOrdering::Relaxed);
    }
}

pub fn record_readback_linear(bytes: u64) {
    if diagnostics_enabled() && bytes != 0 {
        READBACK_LINEAR_BYTES.fetch_add(bytes, AtomicOrdering::Relaxed);
    }
}

pub fn record_residency_settle_ns(ns: u64) {
    if diagnostics_enabled() {
        RESIDENCY_SETTLE_NS.fetch_add(ns, AtomicOrdering::Relaxed);
        RESIDENCY_SETTLE_CALLS.fetch_add(1, AtomicOrdering::Relaxed);
    }
}

pub fn extra_diag_stats() -> ExtraDiagStats {
    ExtraDiagStats {
        pager_copy_fenced_bytes: PAGER_COPY_FENCED_BYTES.load(AtomicOrdering::Relaxed),
        pager_place_calls: PAGER_PLACE_CALLS.load(AtomicOrdering::Relaxed),
        pager_unbind_calls: PAGER_UNBIND_CALLS.load(AtomicOrdering::Relaxed),
        readback_linear_bytes: READBACK_LINEAR_BYTES.load(AtomicOrdering::Relaxed),
        residency_settle_ns: RESIDENCY_SETTLE_NS.load(AtomicOrdering::Relaxed),
        residency_settle_calls: RESIDENCY_SETTLE_CALLS.load(AtomicOrdering::Relaxed),
    }
}

/// Explicit hardware detection state (replaces an ambiguous `bool` that could silently lock `false`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectionState {
    /// Vulkan/platform discovery has not initialized the profile yet.
    Pending,
    /// Confirmed AMD unified-memory APU (with full capability profile).
    ConfirmedAmdApu(HardwareProfile),
    /// Confirmed non-APU / discrete or non-AMD GPU.
    NonApu(HardwareProfile),
    /// Detection incomplete or unsupported environment.
    Unsupported,
}

static DETECTION: OnceLock<DetectionState> = OnceLock::new();

struct RuntimeState {
    coordinator: MemoryCoordinator,
    last_decision: Option<MemoryDecision>,
    last_eval: Option<Instant>,
    pressure_transitions: u64,
    trim_requests: u64,
    high_pressure_ms: u64,
    decoded_chunk_storage_reclaimed_bytes: u64,
    decoded_chunk_storage_retained_bytes: u64,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            coordinator: MemoryCoordinator::default(),
            last_decision: None,
            last_eval: None,
            pressure_transitions: 0,
            trim_requests: 0,
            high_pressure_ms: 0,
            decoded_chunk_storage_reclaimed_bytes: 0,
            decoded_chunk_storage_retained_bytes: 0,
        }
    }
}

impl RuntimeState {
    fn evaluate_at(
        &mut self,
        profile: &HardwareProfile,
        mode: ProfileMode,
        snap: &MemorySnapshot,
        now: Instant,
    ) -> MemoryDecision {
        if let (Some(prev), Some(last)) = (self.last_decision, self.last_eval)
            && now.duration_since(last).as_millis() < 50
        {
            return prev;
        }
        let prev_pressure = self.coordinator.pressure();
        if let Some(last) = self.last_eval
            && prev_pressure >= PressureLevel::High
        {
            self.high_pressure_ms = self
                .high_pressure_ms
                .saturating_add(now.duration_since(last).as_millis() as u64);
        }
        let decision = self.coordinator.evaluate(profile, mode, snap);
        if decision.pressure != prev_pressure {
            self.pressure_transitions = self.pressure_transitions.saturating_add(1);
        }
        self.last_decision = Some(decision);
        self.last_eval = Some(now);
        decision
    }

    fn record_trim_request(&mut self, active: bool) {
        if !active {
            return;
        }
        self.trim_requests = self.trim_requests.saturating_add(1);
    }

    fn record_decoded_chunk_storage(&mut self, reclaimed_bytes: u64, retained_bytes: u64, active: bool) {
        if !active {
            return;
        }
        self.decoded_chunk_storage_reclaimed_bytes = self
            .decoded_chunk_storage_reclaimed_bytes
            .saturating_add(reclaimed_bytes);
        self.decoded_chunk_storage_retained_bytes = retained_bytes;
    }

    fn stats(&self) -> CoordinatorStats {
        CoordinatorStats {
            pressure: self.coordinator.pressure(),
            pressure_transitions: self.pressure_transitions,
            trim_requests: self.trim_requests,
            high_pressure_ms: self.high_pressure_ms,
            decoded_chunk_storage_reclaimed_bytes: self.decoded_chunk_storage_reclaimed_bytes,
            decoded_chunk_storage_retained_bytes: self.decoded_chunk_storage_retained_bytes,
        }
    }
}

/// Cumulative UMA coordinator telemetry snapshot (populated while `POCKETVIN_DIAGNOSTICS=1` or active).
///
/// Note: `decoded_chunk_storage_*` counts `chunks.len() * chunk_bytes` only — it excludes
/// `HashMap` tables, keys, and allocator overhead. All counters except `pressure` and
/// `decoded_chunk_storage_retained_bytes` are cumulative since process start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CoordinatorStats {
    pub pressure: PressureLevel,
    pub pressure_transitions: u64,
    pub trim_requests: u64,
    pub high_pressure_ms: u64,
    pub decoded_chunk_storage_reclaimed_bytes: u64,
    pub decoded_chunk_storage_retained_bytes: u64,
}

static RUNTIME: OnceLock<Mutex<RuntimeState>> = OnceLock::new();

fn runtime() -> &'static Mutex<RuntimeState> {
    RUNTIME.get_or_init(|| Mutex::new(RuntimeState::default()))
}

/// Active `POCKETVIN_PROFILE` mode, read once on first access.
pub fn profile_mode() -> ProfileMode {
    static MODE: OnceLock<ProfileMode> = OnceLock::new();
    *MODE.get_or_init(ProfileMode::from_env)
}

/// Authoritatively initialize the process-wide hardware profile during host/device setup.
/// Calling this more than once is a harmless no-op so the first verified profile stays immutable.
pub fn init_profile(profile: HardwareProfile, is_amd: bool) {
    let state = if is_amd && profile.unified_memory {
        DetectionState::ConfirmedAmdApu(profile)
    } else if profile.total_ram_bytes == 0 && profile.logical_cpus == 0 {
        DetectionState::Unsupported
    } else {
        DetectionState::NonApu(profile)
    };
    let _ = DETECTION.set(state);
}

/// Return the current explicit detection state without caching a premature `false`.
pub fn detection_state() -> DetectionState {
    DETECTION.get().copied().unwrap_or(DetectionState::Pending)
}

/// Return the initialized [`HardwareProfile`], if [`init_profile`] has already run.
pub fn hardware_profile() -> Option<HardwareProfile> {
    match detection_state() {
        DetectionState::ConfirmedAmdApu(p) | DetectionState::NonApu(p) => Some(p),
        DetectionState::Pending | DetectionState::Unsupported => None,
    }
}

/// True only when an explicit handheld bundle (`deck`/`z1e`) was requested OR detection explicitly
/// confirmed an AMD unified-memory APU (returns `false` while `Pending` without caching it).
pub fn detected_amd_apu() -> bool {
    match detection_state() {
        DetectionState::ConfirmedAmdApu(_) => true,
        DetectionState::Pending | DetectionState::NonApu(_) | DetectionState::Unsupported => false,
    }
}

/// True when the user explicitly opted into a handheld bundle (`POCKETVIN_PROFILE=deck|z1e`).
pub fn bundle_opt_in() -> bool {
    matches!(profile_mode(), ProfileMode::Deck | ProfileMode::Z1e)
}

/// Backwards-compatible alias: true only when a handheld bundle (`deck`/`z1e`) is explicitly enabled.
/// Under default `POCKETVIN_PROFILE=auto`, experimental tuning stays conservative (`false`) until
/// each knob is individually hardware-verified.
pub fn apu_active() -> bool {
    bundle_opt_in()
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

/// Returns `true` when at least `50 ms` elapsed since the last [`update_memory_snapshot`] call.
/// Callers can guard expensive OS memory syscalls (`mem::available()`) behind this check.
pub fn should_sample_memory() -> bool {
    let state = runtime().lock().unwrap_or_else(|e| e.into_inner());
    match state.last_eval {
        Some(last) => last.elapsed().as_millis() >= 50,
        None => true,
    }
}

/// Feed a fresh [`MemorySnapshot`] into the single process-wide [`MemoryCoordinator`].
/// Re-evaluates at most once per `50 ms` interval so subsystems share one immutable decision
/// with hysteresis instead of oscillating or re-querying independently.
pub fn update_memory_snapshot(snap: MemorySnapshot) -> MemoryDecision {
    let profile = hardware_profile().unwrap_or_default();
    let mode = profile_mode();
    let now = Instant::now();
    let mut state = runtime().lock().unwrap_or_else(|e| e.into_inner());
    state.evaluate_at(&profile, mode, &snap, now)
}

/// Record a coordinator-triggered heap trim request (no-op unless diagnostics or coordinator is active).
pub fn record_trim_request() {
    let active = diagnostics_enabled() || uma_coordinator_enabled();
    if !active {
        return;
    }
    let mut state = runtime().lock().unwrap_or_else(|e| e.into_inner());
    state.record_trim_request(active);
}

/// Record decoded chunk-storage bytes (`chunks.len() * chunk_bytes`, excluding map/key/allocator
/// overhead) reclaimed and retained after a trim pass.
pub fn record_decoded_chunk_storage(reclaimed_bytes: u64, retained_bytes: u64) {
    let active = diagnostics_enabled() || uma_coordinator_enabled();
    if !active {
        return;
    }
    let mut state = runtime().lock().unwrap_or_else(|e| e.into_inner());
    state.record_decoded_chunk_storage(reclaimed_bytes, retained_bytes, active);
}

/// Snapshot cumulative coordinator statistics without changing policy state.
pub fn coordinator_stats() -> CoordinatorStats {
    let state = runtime().lock().unwrap_or_else(|e| e.into_inner());
    state.stats()
}

/// Read the latest cached [`MemoryDecision`] without re-evaluating or allocating.
pub fn last_memory_decision() -> Option<MemoryDecision> {
    runtime().lock().unwrap_or_else(|e| e.into_inner()).last_decision
}

// ---------------------------------------------------------------------------
// Per-feature opt-in switches (default OFF under `auto`; ON under `deck`/`z1e`
// only for bundle-safe experiments, and always individually overridable).
// ---------------------------------------------------------------------------

/// `POCKETVIN_APU_UNIFIED_POOLS`: compact `16 MiB` unified pool / `32–64 MiB` spare policy (`host.rs`).
pub fn use_compact_unified_pools() -> bool {
    env_flag("POCKETVIN_APU_UNIFIED_POOLS").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_SMALL_BLOCK_RESERVE`: 8 spare blocks instead of 32 (`pager_vram.rs`).
pub fn small_block_reserve_enabled() -> bool {
    env_flag("POCKETVIN_SMALL_BLOCK_RESERVE").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_SLIM_RESERVE`: slim card reserve on `< 15 GiB` (`residency.rs`).
pub fn slim_reserve_enabled() -> bool {
    env_flag("POCKETVIN_SLIM_RESERVE").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_START_HEAPS_ON_DEMAND`: 2 MiB demand-commit for the 3 start heaps (`start_heaps.rs`).
pub fn start_heaps_on_demand_enabled() -> bool {
    env_flag("POCKETVIN_START_HEAPS_ON_DEMAND").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_DSTORAGE_TUNING`: RAM-scaled `dstorage` reserve/floor and `keeps=4` (`dstorage/blocks.rs`).
pub fn dstorage_tuning_enabled() -> bool {
    env_flag("POCKETVIN_DSTORAGE_TUNING").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_UMA_COORDINATOR`: enable active coordinator pressure decisions in `residency.rs`.
pub fn uma_coordinator_enabled() -> bool {
    env_flag("POCKETVIN_UMA_COORDINATOR").unwrap_or(false)
}

/// `POCKETVIN_TOPOLOGY_SHARE_CACHE`: allow single-L3 `share_one_cache` on <12T / Linux (`topology.rs`).
pub fn topology_share_cache_enabled() -> bool {
    env_flag("POCKETVIN_TOPOLOGY_SHARE_CACHE").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_WORK_POOL_TUNING`: cap `work_pool` workers & finish spins on APUs (`work_pool.rs`).
pub fn work_pool_tuning_enabled() -> bool {
    env_flag("POCKETVIN_WORK_POOL_TUNING").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_SPIN_TUNING`: lower `CRITICAL_SPIN_CAP` from `1024` to `96` (`spin_fixes.rs`).
pub fn spin_tuning_enabled() -> bool {
    env_flag("POCKETVIN_SPIN_TUNING").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_SENDER_TUNING`: shorten `pengvin-send` linger ticks (`queue/sender.rs`).
pub fn sender_tuning_enabled() -> bool {
    env_flag("POCKETVIN_SENDER_TUNING").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_PACING_TUNING`: lower frame-pacing busy-spin tail from `150 µs` to `35 µs` (`pacing.rs`).
pub fn pacing_tuning_enabled() -> bool {
    env_flag("POCKETVIN_PACING_TUNING").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_COMPILER_PERMIT_CAP`: cap `heavy_permits()` to `1` during gameplay (`compiler.rs`).
pub fn compiler_permit_cap_enabled() -> bool {
    env_flag("POCKETVIN_COMPILER_PERMIT_CAP").unwrap_or_else(bundle_opt_in)
}

/// `POCKETVIN_HOST_CACHED_SPILL`: prefer `HOST_CACHED` over write-combined spill memory (`host.rs`).
/// Always opt-in (not included in bundle until hardware-verified).
pub fn prefer_host_cached_spill() -> bool {
    env_flag("POCKETVIN_HOST_CACHED_SPILL").unwrap_or(false)
}

/// `POCKETVIN_NO_SHADOW`: pass `VK_UNIFIED_MEMORY_BIND_NO_SHADOW_BIT_PENGVIN` into RADV (`provider.rs`).
/// Note: driver-side only — Rust-side `feed/` shadow tracking still runs. Always opt-in.
pub fn zero_copy_no_shadow() -> bool {
    env_flag("POCKETVIN_NO_SHADOW").unwrap_or(false)
}

/// `POCKETVIN_DISABLE_ARENA_COPIES`: skip 100 MiB `CARD_CONSTANTS`/`CARD_SKINS`/`CARD_SCENE_TABLES` copies.
/// Always opt-in until hardware-verified.
pub fn disable_arena_copies() -> bool {
    env_flag("POCKETVIN_DISABLE_ARENA_COPIES").unwrap_or(false)
}

/// `POCKETVIN_DIAGNOSTICS`: enable opt-in periodic aggregated diagnostic counters (zero policy changes).
pub fn diagnostics_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_DIAGNOSTICS").unwrap_or(false))
}

/// Optional override to test `PRESENT_BESIDE` on AMD/RADV (`POCKETVIN_PRESENT_BESIDE=1|0`).
pub fn present_beside_override() -> Option<bool> {
    env_flag("POCKETVIN_PRESENT_BESIDE")
}

fn parse_clamped_i32(raw: &str, min: i32, max: i32) -> Option<i32> {
    raw.trim().parse::<i32>().ok().map(|v| v.clamp(min, max))
}

fn parse_clamped_usize(raw: &str, min: usize, max: usize) -> Option<usize> {
    raw.trim()
        .parse::<usize>()
        .ok()
        .filter(|&v| v >= 1)
        .map(|v| v.clamp(min, max))
}

/// `POCKETVIN_DSTORAGE_WORKER_NICE`: optional override for `dstorage` worker nice value (`-15..=19`).
/// Always opt-in (`None` preserves stock `WORKER_NICE = 10`, which maps to `THREAD_PRIORITY_LOWEST` on Windows).
pub fn dstorage_worker_nice() -> Option<i32> {
    static VALUE: OnceLock<Option<i32>> = OnceLock::new();
    *VALUE.get_or_init(|| {
        std::env::var("POCKETVIN_DSTORAGE_WORKER_NICE")
            .ok()
            .and_then(|raw| parse_clamped_i32(&raw, -15, 19))
    })
}

/// `POCKETVIN_DSTORAGE_WHILE_DRAWING`: optional override for `dstorage` packed decode limit while drawing (`1..=max`).
/// Always opt-in (`None` preserves stock `WHILE_DRAWING = 2`).
pub fn dstorage_while_drawing(max: usize) -> Option<usize> {
    static VALUE: OnceLock<Option<usize>> = OnceLock::new();
    let raw = *VALUE.get_or_init(|| {
        std::env::var("POCKETVIN_DSTORAGE_WHILE_DRAWING")
            .ok()
            .and_then(|s| parse_clamped_usize(&s, 1, usize::MAX))
    });
    raw.map(|v| v.clamp(1, max.max(1)))
}

/// `POCKETVIN_DSTORAGE_SIX_CORES`: optional override for 6-core `dstorage` decode cap (`1..=max`).
/// Always opt-in (`None` preserves stock `SIX_CORES = 4`).
pub fn dstorage_six_cores(max: usize) -> Option<usize> {
    static VALUE: OnceLock<Option<usize>> = OnceLock::new();
    let raw = *VALUE.get_or_init(|| {
        std::env::var("POCKETVIN_DSTORAGE_SIX_CORES")
            .ok()
            .and_then(|s| parse_clamped_usize(&s, 1, usize::MAX))
    });
    raw.map(|v| v.clamp(1, max.max(1)))
}

/// `POCKETVIN_DSTORAGE_FAST_PATIENCE`: opt-in faster `dstorage` draw-gate patience
/// (`80/100 ms` on foot, `25/20 ms` driving) instead of stock (`300/500 ms` on foot, `80/40 ms` driving).
/// Always opt-in (`false` under `auto` and `deck`/`z1e` bundles).
pub fn dstorage_fast_patience() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_DSTORAGE_FAST_PATIENCE").unwrap_or(false))
}

/// `POCKETVIN_RDNA3_NATIVE_SHADERS`: opt-in selector for `primary_shade_gfx11` on RDNA 3 (`gfx11`).
/// Always opt-in (`false` under `auto` and `deck`/`z1e` bundles) until output-verified on real Z1E hardware.
pub fn rdna3_native_shaders_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_RDNA3_NATIVE_SHADERS").unwrap_or(false))
}

/// `POCKETVIN_SYNC_SWAPCHAIN_TEARDOWN`: opt-in synchronous WDDM2 swapchain teardown & full queue drain
/// on recreation (`swapchain.rs`). Always opt-in (`false` under `auto` and `deck`/`z1e` bundles).
pub fn sync_swapchain_teardown_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_SYNC_SWAPCHAIN_TEARDOWN").unwrap_or(false))
}

/// `POCKETVIN_COMPILE_THREADS`: optional override for shader-compiler `host_threads()` (`1..=max`).
/// Always opt-in (`None` preserves host logical CPU count).
pub fn compile_threads_override(max: usize) -> Option<usize> {
    static VALUE: OnceLock<Option<usize>> = OnceLock::new();
    let raw = *VALUE.get_or_init(|| {
        std::env::var("POCKETVIN_COMPILE_THREADS")
            .ok()
            .and_then(|s| parse_clamped_usize(&s, 1, usize::MAX))
    });
    raw.map(|v| v.clamp(1, max.max(1)))
}

fn parse_mib_bytes(raw: &str) -> Option<u64> {
    raw.trim().parse::<u64>().ok().map(|mib| mib.saturating_mul(1 << 20))
}

/// `POCKETVIN_COMMIT_HEADROOM_MB`: optional Windows commit-charge floor (MiB) for background shader compiles.
/// Always opt-in (`0` disables the commit-charge gate).
pub fn compile_commit_headroom_bytes() -> u64 {
    static BYTES: OnceLock<u64> = OnceLock::new();
    *BYTES.get_or_init(|| {
        std::env::var("POCKETVIN_COMMIT_HEADROOM_MB")
            .ok()
            .and_then(|s| parse_mib_bytes(&s))
            .unwrap_or(0)
    })
}

/// `POCKETVIN_TITLE_OPT`: master opt-in switch for byte-verified guest-CPU micro-optimizations
/// ported from `recompdev/tequila` (`title_opt.rs`, GPL-3.0-or-later). Always opt-in (`false`).
pub fn title_opt_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT").unwrap_or(false))
}

/// `POCKETVIN_TITLE_OPT_DIV4`: opt-in constant `div rcx` (4) -> `shr eax, 2` at `+0x4d9f2f8`.
/// Falls back to `POCKETVIN_TITLE_OPT` when unset; always default `false`.
pub fn title_opt_div4_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT_DIV4").unwrap_or_else(title_opt_enabled))
}

/// `POCKETVIN_TITLE_OPT_FAST_SCAN`: opt-in AVX2 128-byte `vptest` sparse scan at `+0x4da9ec0`.
/// Falls back to `POCKETVIN_TITLE_OPT` when unset; always default `false`.
pub fn title_opt_fast_scan_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT_FAST_SCAN").unwrap_or_else(title_opt_enabled))
}

/// `POCKETVIN_TITLE_OPT_CAS_ADD`: opt-in 44-site `[gfxContext+0x12198]` CAS -> `LOCK ADD`/`LOCK XADD`.
/// Falls back to `POCKETVIN_TITLE_OPT` when unset; always default `false`.
pub fn title_opt_cas_add_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT_CAS_ADD").unwrap_or_else(title_opt_enabled))
}

/// `POCKETVIN_TITLE_OPT_PSO_CACHE`: opt-in per-thread content-keyed L1 cache over `+0xb5a5d0`
/// with teardown generation tracking on `+0x2482c70` entry (`extern "win64"`).
/// Falls back to `POCKETVIN_TITLE_OPT` when unset; always default `false`.
pub fn title_opt_pso_cache_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT_PSO_CACHE").unwrap_or_else(title_opt_enabled))
}

/// `POCKETVIN_TITLE_OPT_PSO_VERIFY`: diagnostic parity check for `POCKETVIN_TITLE_OPT_PSO_CACHE`
/// (always calls `orig` on cache hits and logs mismatches). Always default `false` even when
/// `POCKETVIN_TITLE_OPT=1`.
pub fn title_opt_pso_verify_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT_PSO_VERIFY").unwrap_or(false))
}

/// `POCKETVIN_TITLE_OPT_RT_PREFETCH`: opt-in bounded 4-record `prefetcht0` lookahead in the
/// serial RT scene collector (`+0x3262703`, bit-exact hint). Falls back to `POCKETVIN_TITLE_OPT`
/// when unset; always default `false`.
pub fn title_opt_rt_prefetch_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT_RT_PREFETCH").unwrap_or_else(title_opt_enabled))
}

/// `POCKETVIN_TITLE_OPT_STALE_JOB`: opt-in stale-object guard on the job worker (`+0x27EFAC`),
/// ported from `tequila v2.0.0` (`stale_job.rs`, `extern "win64"`). Falls back to
/// `POCKETVIN_TITLE_OPT` when unset; always default `false`.
pub fn title_opt_stale_job_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT_STALE_JOB").unwrap_or_else(title_opt_enabled))
}

/// `POCKETVIN_TITLE_OPT_SCRIPT_RATE`: opt-in cap of script-reported FPS (`+0x3E87E6E`) at `60`
/// without altering actual render FPS (`script_rate.rs`, `extern "win64"`). Falls back to
/// `POCKETVIN_TITLE_OPT` when unset; always default `false`.
pub fn title_opt_script_rate_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_flag("POCKETVIN_TITLE_OPT_SCRIPT_RATE").unwrap_or_else(title_opt_enabled))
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
    fn detection_state_starts_pending_and_defaults_conservative() {
        assert_eq!(detection_state(), DetectionState::Pending);
        assert!(!detected_amd_apu());
        assert!(!apu_active());
        assert!(!uma_coordinator_enabled());
        assert!(!prefer_host_cached_spill());
        assert!(!zero_copy_no_shadow());
        assert!(!disable_arena_copies());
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
    fn profile_mode_off_stays_normal_on_tight_16gb_memory() {
        let tight = MemorySnapshot {
            physical_total: 16 * GIB,
            host_available: 64 * MIB,
            gpu_heap_budget: Some(2 * GIB),
            gpu_heap_usage: Some(1984 * MIB),
            ..Default::default()
        };
        let mut coord = MemoryCoordinator::new(1, 1);
        assert_eq!(
            coord.evaluate(&deck_16gb(), ProfileMode::Off, &tight).pressure,
            PressureLevel::Normal
        );
        let pc_16gb = HardwareProfile {
            unified_memory: false,
            total_ram_bytes: 16 * GIB,
            ..desktop_32gb()
        };
        assert_eq!(
            coord.evaluate(&pc_16gb, ProfileMode::Off, &tight).pressure,
            PressureLevel::Normal
        );
        assert!(coord.evaluate(&pc_16gb, ProfileMode::Auto, &tight).pressure >= PressureLevel::High);
    }

    #[test]
    fn dstorage_override_parsers_clamp_and_default_conservative() {
        assert_eq!(dstorage_worker_nice(), None);
        assert_eq!(dstorage_while_drawing(8), None);
        assert_eq!(dstorage_six_cores(8), None);
        assert!(!dstorage_fast_patience());

        assert_eq!(parse_clamped_i32(" 0 ", -15, 19), Some(0));
        assert_eq!(parse_clamped_i32("-25", -15, 19), Some(-15));
        assert_eq!(parse_clamped_i32("40", -15, 19), Some(19));
        assert_eq!(parse_clamped_i32("bad", -15, 19), None);

        assert_eq!(parse_clamped_usize("0", 1, 8), None);
        assert_eq!(parse_clamped_usize("4", 1, 8), Some(4));
        assert_eq!(parse_clamped_usize("99", 1, 8), Some(8));
        assert_eq!(parse_clamped_usize("-1", 1, 8), None);

        assert!(!rdna3_native_shaders_enabled());
        assert!(!sync_swapchain_teardown_enabled());
        assert_eq!(compile_threads_override(16), None);
        assert_eq!(compile_commit_headroom_bytes(), 0);
        assert_eq!(parse_mib_bytes(" 4096 "), Some(4096 << 20));
        assert_eq!(parse_mib_bytes("0"), Some(0));
        assert_eq!(parse_mib_bytes("bad"), None);

        assert!(!title_opt_enabled());
        assert!(!title_opt_div4_enabled());
        assert!(!title_opt_fast_scan_enabled());
        assert!(!title_opt_cas_add_enabled());
        assert!(!title_opt_pso_cache_enabled());
        assert!(!title_opt_pso_verify_enabled());
        assert!(!title_opt_rt_prefetch_enabled());
        assert!(!title_opt_stale_job_enabled());
        assert!(!title_opt_script_rate_enabled());
    }

    #[test]
    fn runtime_caches_single_decision_per_interval() {
        let snap = MemorySnapshot {
            physical_total: 16 * GIB,
            host_available: 8 * GIB,
            ..Default::default()
        };
        let first = update_memory_snapshot(snap);
        let second = last_memory_decision().expect("decision cached");
        assert_eq!(first, second);
        assert!(!diagnostics_enabled());
        let stats = coordinator_stats();
        assert_eq!(stats.pressure, PressureLevel::Normal);
    }

    #[test]
    fn coordinator_tracks_transitions_without_jitter() {
        let p = deck_16gb();
        let mut coord = MemoryCoordinator::new(2, 3);
        let mut transitions = 0u64;
        let calm = MemorySnapshot {
            physical_total: 16 * GIB,
            host_available: 6 * GIB,
            ..Default::default()
        };
        let tight = MemorySnapshot {
            physical_total: 16 * GIB,
            host_available: 128 * MIB,
            gpu_heap_budget: Some(2 * GIB),
            gpu_heap_usage: Some(1950 * MIB),
            ..Default::default()
        };
        let prev = coord.pressure();
        let d1 = coord.evaluate(&p, ProfileMode::Auto, &tight);
        if d1.pressure != prev {
            transitions += 1;
        }
        assert_eq!(transitions, 0, "single tight sample must not transition");
        let d2 = coord.evaluate(&p, ProfileMode::Auto, &tight);
        if d2.pressure != prev {
            transitions += 1;
        }
        assert_eq!(transitions, 1, "second tight sample should transition");
        let _ = coord.evaluate(&p, ProfileMode::Auto, &calm);
        assert!(coord.pressure() >= PressureLevel::High);
    }

    #[test]
    fn runtime_pressure_duration_tracks_only_high_and_above() {
        use std::time::Duration;
        let p = deck_16gb();
        let mut state = RuntimeState::default();
        let t0 = Instant::now();
        let calm = MemorySnapshot {
            physical_total: 16 * GIB,
            host_available: 8 * GIB,
            ..Default::default()
        };
        let tight = MemorySnapshot {
            physical_total: 16 * GIB,
            host_available: 128 * MIB,
            gpu_heap_budget: Some(2 * GIB),
            gpu_heap_usage: Some(1950 * MIB),
            ..Default::default()
        };

        // Normal pressure must not accumulate duration.
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &calm, t0);
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &calm, t0 + Duration::from_millis(200));
        assert_eq!(state.stats().high_pressure_ms, 0);
        assert_eq!(state.stats().pressure_transitions, 0);

        // First tight sample stays Normal (enter_samples = 2).
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0 + Duration::from_millis(300));
        assert_eq!(state.stats().pressure, PressureLevel::Normal);
        assert_eq!(state.stats().high_pressure_ms, 0);

        // Second tight sample enters High/Critical; transition tick itself adds 0 ms.
        let d_enter = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0 + Duration::from_millis(400));
        assert!(d_enter.pressure >= PressureLevel::High);
        assert_eq!(state.stats().pressure_transitions, 1);
        assert_eq!(state.stats().high_pressure_ms, 0);

        // Subsequent evaluations while >= High accumulate elapsed duration accurately.
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0 + Duration::from_millis(520));
        assert_eq!(state.stats().high_pressure_ms, 120);

        // Calm samples accumulate until exit_samples = 4 drops back to Normal.
        for i in 1..=3 {
            let _ = state.evaluate_at(&p, ProfileMode::Auto, &calm, t0 + Duration::from_millis(520 + 100 * i));
            assert!(state.stats().pressure >= PressureLevel::High);
        }
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &calm, t0 + Duration::from_millis(920));
        assert_eq!(state.stats().pressure, PressureLevel::Normal);
        assert_eq!(state.stats().pressure_transitions, 2);
        assert_eq!(state.stats().high_pressure_ms, 520);

        // Further Normal samples must stop accumulating high_pressure_ms.
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &calm, t0 + Duration::from_millis(1200));
        assert_eq!(state.stats().high_pressure_ms, 520);
    }

    #[test]
    fn runtime_no_duration_while_elevated() {
        use std::time::Duration;
        let p = deck_16gb();
        let mut state = RuntimeState::default();
        let t0 = Instant::now();
        let margin = p.base_safety_margin_bytes();
        let elevated = MemorySnapshot {
            physical_total: 16 * GIB,
            // usable_ceiling = host_available - margin, put it at 3/4 of margin => Elevated (< margin, >= margin/2).
            host_available: margin + (margin * 3) / 4,
            ..Default::default()
        };
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &elevated, t0);
        let d = state.evaluate_at(&p, ProfileMode::Auto, &elevated, t0 + Duration::from_millis(100));
        assert_eq!(d.pressure, PressureLevel::Elevated);
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &elevated, t0 + Duration::from_millis(350));
        assert_eq!(state.stats().high_pressure_ms, 0);
        assert_eq!(state.stats().pressure_transitions, 1);
    }

    #[test]
    fn runtime_trim_and_decoded_chunk_storage_accounting() {
        let mut state = RuntimeState::default();

        // Inactive (diagnostics & coordinator both off) must be strict no-ops.
        state.record_trim_request(false);
        state.record_decoded_chunk_storage(64 * MIB, 128 * MIB, false);
        assert_eq!(state.stats().trim_requests, 0);
        assert_eq!(state.stats().decoded_chunk_storage_reclaimed_bytes, 0);
        assert_eq!(state.stats().decoded_chunk_storage_retained_bytes, 0);

        // Active accumulates trim requests & reclaimed bytes; retained reflects latest pass.
        state.record_trim_request(true);
        state.record_trim_request(true);
        state.record_decoded_chunk_storage(32 * MIB, 96 * MIB, true);
        state.record_decoded_chunk_storage(16 * MIB, 80 * MIB, true);

        let stats = state.stats();
        assert_eq!(stats.trim_requests, 2);
        assert_eq!(stats.decoded_chunk_storage_reclaimed_bytes, 48 * MIB);
        assert_eq!(stats.decoded_chunk_storage_retained_bytes, 80 * MIB);
    }

    #[test]
    fn runtime_respects_profile_mode_off_on_non_tight_hardware() {
        use std::time::Duration;
        let pc = desktop_32gb();
        let mut state = RuntimeState::default();
        let t0 = Instant::now();
        let tight = MemorySnapshot {
            physical_total: 32 * GIB,
            host_available: 128 * MIB,
            gpu_heap_budget: Some(4 * GIB),
            gpu_heap_usage: Some(3900 * MIB),
            ..Default::default()
        };
        // Non-tight non-APU stays Normal under ProfileMode::Off even with tight snapshot.
        let _ = state.evaluate_at(&pc, ProfileMode::Off, &tight, t0);
        let d_off = state.evaluate_at(&pc, ProfileMode::Off, &tight, t0 + Duration::from_millis(100));
        assert_eq!(d_off.pressure, PressureLevel::Normal);
        assert_eq!(state.stats().pressure_transitions, 0);
        assert_eq!(state.stats().high_pressure_ms, 0);

        // Same hardware forced into Deck bundle escalates under the same tight snapshot.
        let _ = state.evaluate_at(&pc, ProfileMode::Deck, &tight, t0 + Duration::from_millis(200));
        let d_on = state.evaluate_at(&pc, ProfileMode::Deck, &tight, t0 + Duration::from_millis(300));
        assert!(d_on.pressure >= PressureLevel::High);
        assert_eq!(state.stats().pressure_transitions, 1);
    }

    #[test]
    fn runtime_ignores_repeated_snapshots_within_50ms_window() {
        use std::time::Duration;
        let p = deck_16gb();
        let mut state = RuntimeState::default();
        let t0 = Instant::now();
        let tight = MemorySnapshot {
            physical_total: 16 * GIB,
            host_available: 128 * MIB,
            gpu_heap_budget: Some(2 * GIB),
            gpu_heap_usage: Some(1950 * MIB),
            ..Default::default()
        };
        let d0 = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0);
        assert_eq!(d0.pressure, PressureLevel::Normal);

        // Repeated calls < 50 ms later must return cached decision without advancing hysteresis.
        let d1 = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0 + Duration::from_millis(10));
        let d2 = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0 + Duration::from_millis(49));
        assert_eq!(d1, d0);
        assert_eq!(d2, d0);
        assert_eq!(state.stats().pressure, PressureLevel::Normal);
        assert_eq!(state.stats().pressure_transitions, 0);

        // At 50 ms the second sample evaluates and escalates.
        let d3 = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0 + Duration::from_millis(50));
        assert!(d3.pressure >= PressureLevel::High);
        assert_eq!(state.stats().pressure_transitions, 1);

        // Repeated calls inside the next 50 ms window must not accumulate high_pressure_ms.
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0 + Duration::from_millis(80));
        assert_eq!(state.stats().high_pressure_ms, 0);

        // At +50 ms from transition tick, exactly 50 ms is accumulated.
        let _ = state.evaluate_at(&p, ProfileMode::Auto, &tight, t0 + Duration::from_millis(100));
        assert_eq!(state.stats().high_pressure_ms, 50);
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
