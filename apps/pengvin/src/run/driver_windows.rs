//! Windows: PengVIn's own driver (`deps/mesa-inst`) for AMD cards, the card's own Windows driver for
//! others. It stands on AMD's kernel part, so another card or another AMD release may refuse it: it is tried in a process
//! of its own until that pair has been seen to run, and the title does not start without it.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use pengvin_core::gpu::{AMD, Gpu, gpus};
use serde::{Deserialize, Serialize};

use super::driver::Driver;
use crate::settings::{Settings, Vulkan};

#[derive(Serialize, Deserialize)]
struct Tried {
    /// The driver's file, the cards and AMD's release it was tried with.
    with: String,
    /// Why it cannot be used, `None` if it runs.
    refused: Option<String>,
}

fn record(settings: &Settings) -> PathBuf {
    settings.paths.cache.join("driver-check.json")
}

fn with(icd: &Path, cards: &[Gpu]) -> Option<String> {
    // By content: an update that brings the same driver unpacks it with another date.
    let mut library = blake3::Hasher::new();
    library.update_reader(std::fs::File::open(super::driver::library_of(icd)?).ok()?).ok()?;
    let library = library.finalize().to_hex();
    let cards: Vec<_> = cards.iter().map(|gpu| format!("{:04x}:{}:{}", gpu.vendor, gpu.device, gpu.revision)).collect();
    let release = pengvin_core::gpu::driver_release().unwrap_or_default();
    Some(format!("{library} {} {release:x}", cards.join(",")))
}

fn tried(settings: &Settings, cards: &[Gpu]) -> Option<Tried> {
    let now = with(&settings.paths.radv_icd(), cards)?;
    let text = std::fs::read_to_string(record(settings)).ok()?;
    serde_json::from_str::<Tried>(&text).ok().filter(|tried| tried.with == now)
}

fn amd(settings: &Settings, cards: &[Gpu]) -> bool {
    match settings.driver.gpu {
        Some(card) => card.vendor == AMD,
        None => cards.iter().max_by_key(|gpu| gpu.memory).is_some_and(|gpu| gpu.vendor == AMD),
    }
}

/// `Ok`: PengVIn's driver; `Err`: why it is the card's own. An AMD card never gets AMD's own: the title is slow and broken
/// on it, so without ours it does not start (`Driver::problem`, `make_sure`).
pub(super) fn ours(settings: &Settings, cards: &[Gpu]) -> Result<(), String> {
    if amd(settings, cards) { Ok(()) } else { Err("the card's own Windows driver".to_owned()) }
}

/// Before a launch: tries the driver if this pair has not been seen to run yet. `Err` is what the player is told.
pub(crate) fn make_sure(settings: &Settings) -> Result<(), String> {
    let cards = gpus();
    // Asked for by name it is used without a try.
    if !amd(settings, &cards) || matches!(settings.driver.vulkan, Vulkan::Radv | Vulkan::Manifest { .. })
        || !settings.paths.radv_icd().is_file() || tried(settings, &cards).is_some_and(|tried| tried.refused.is_none())
    {
        return Ok(());
    }
    let Some(with) = with(&settings.paths.radv_icd(), &cards) else { return Ok(()) };
    let start = Instant::now();
    if let Err(why) = attempt(settings) {
        tracing::error!(%why, "PengVIn's driver does not run here: the title is not started");
        // No session has begun, so there is no log yet: this one is what a report needs.
        let file = settings.paths.logs.join("driver-check.txt");
        let _ = std::fs::create_dir_all(&settings.paths.logs);
        let release = pengvin_core::gpu::driver_release().map_or_else(String::new, |release| format!("driver {release:x}"));
        let _ = std::fs::write(&file, format!("{}\n{release}\n{with}\n{why}\n", super::pc_windows::windows()));
        return Err(pengvin_gpu::vk::own_driver::not_started().to_owned());
    }
    tracing::info!(ms = start.elapsed().as_millis() as u64, "PengVIn's driver runs on this card");
    let text = serde_json::to_string(&Tried { with, refused: None }).expect("plain strings");
    let file = record(settings);
    if let Err(why) = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, text)) {
        tracing::warn!(%why, "could not keep the result of the driver check");
    }
    Ok(())
}

fn attempt(settings: &Settings) -> Result<(), String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const LONGEST: Duration = Duration::from_secs(60);
    let failed = |error: std::io::Error| error.to_string();
    let said = tempfile::NamedTempFile::new().map_err(failed)?;
    let mut child = Command::new(std::env::current_exe().map_err(failed)?)
        .args(["win-check", "--card"])
        .envs(Driver::radv(settings).env(settings))
        .env("PENGVIN_TEST_BACKGROUND", "1")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(said.reopen().map_err(failed)?)
        .spawn()
        .map_err(failed)?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            break status;
        }
        if start.elapsed() > LONGEST {
            let _ = child.kill();
            return Err("no answer in a minute".to_owned());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if status.success() {
        return Ok(());
    }
    let said = std::fs::read(said.path()).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    let last = said.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("nothing said").trim();
    // The driver tells what Windows refused before the last line, which only says that it did not start.
    let driver: Vec<_> = said.lines().map(str::trim).filter(|line| line.contains("radv") && *line != last).collect();
    let driver = driver[driver.len().saturating_sub(12)..].join("; ");
    Err(if driver.is_empty() { format!("{last} {status}") } else { format!("{last} {status} ({driver})") })
}
