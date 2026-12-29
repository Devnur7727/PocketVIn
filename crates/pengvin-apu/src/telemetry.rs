//! Immutable, timestamped telemetry snapshots shared across subsystems.
//!
//! IMPORTANT: On UMA devices, `gpu_heap_usage`, process RSS, and `title_memory` can describe
//! overlapping physical pages. Consumers must never blindly sum all fields.

/// Host + GPU memory accounting snapshot at a single point in time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemorySnapshot {
    pub physical_total: u64,
    pub host_available: u64,
    pub process_limit_remaining: Option<u64>,
    pub gpu_heap_budget: Option<u64>,
    pub gpu_heap_usage: Option<u64>,
    pub title_memory: u64,
    pub gpu_resident_bytes: u64,
    pub upload_pool_bytes: u64,
    pub streaming_cache_bytes: u64,
    pub shader_cache_bytes: u64,
}

/// High-level workload pressure signals fed into the CPU/streaming policies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkloadState {
    pub cpu_pressure: u8,
    pub gpu_waiting_for_work: bool,
    pub memory_bandwidth_pressure: u8,
    pub streaming_backlog_bytes: u64,
    pub shader_backlog: u32,
}

/// Optional platform power and thermal readings (`None` when a driver does not expose a sensor).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PowerTelemetry {
    pub cpu_busy_percent: Option<u8>,
    pub gpu_busy_percent: Option<u8>,
    pub temperature_c: Option<u16>,
    pub power_watts: Option<f32>,
    pub thermal_limited: Option<bool>,
    pub power_limited: Option<bool>,
}

/// Complete timestamped snapshot evaluated by the policy engine.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TelemetrySnapshot {
    pub timestamp_ms: u64,
    pub memory: MemorySnapshot,
    pub workload: WorkloadState,
    pub power: PowerTelemetry,
}
