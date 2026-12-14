//! The governor: keeps the engine honest about the machine it runs on.
//!
//! Every 30 s it samples measured decode speed, free memory, battery and — when
//! the machine exposes one — CPU temperature. ACPI is read first. When that
//! class is empty, the `_TZ.CPUZ` performance counter is used instead. Heat
//! eases before it stops: above 75 °C the next start uses half the cores,
//! above 80 °C it drops one tier, and above 85 °C it pauses. Speed and memory
//! floors from `docs/01-PHASE-1-MVP.md` (Slice 3) still drop one tier. A laptop
//! with neither reading is not guessed; a decode rate that falls to half the
//! previous reading is treated as pressure instead. Each action leaves a notice.
//!
//! Actions are edge-triggered: one condition acts once, not on every tick, so
//! restarting the engine by hand is respected as the user's override instead of
//! being undone 30 seconds later. See ADR-012.

use std::sync::Mutex as StdMutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::Manager;

use crate::AppState;
use crate::llm;

pub const INTERVAL_SECS: u64 = 30;

/// One tier's policy. Thresholds and the words the user sees are kept together,
/// so a notice can never quote a different number than the one that fired.
struct Policy {
    /// Below this a local model is not worth waiting for; a smaller one is faster.
    min_tok: f32,
    /// llama.cpp needs headroom for the next graph and the KV cache.
    min_ram: u64,
    slow: &'static str,
    low_ram: &'static str,
}

/// Tier-aware policies: T0=Rescue, T1=Baseline (the 8 GB target), T2=Standard,
/// T3=Large, T4=High-end. A machine with more memory can wait for a bigger
/// model, so both thresholds rise with the tier. T0 and T1 keep the original
/// numbers from Slice 3.
const POLICIES: [Policy; 5] = [
    Policy {
        min_tok: 3.0,
        min_ram: 200,
        slow: "the model runs below 3 tok/s",
        low_ram: "free memory fell below 200 MB",
    },
    Policy {
        min_tok: 4.0,
        min_ram: 400,
        slow: "the model runs below 4 tok/s",
        low_ram: "free memory fell below 400 MB",
    },
    Policy {
        min_tok: 5.0,
        min_ram: 500,
        slow: "the model runs below 5 tok/s",
        low_ram: "free memory fell below 500 MB",
    },
    Policy {
        min_tok: 6.0,
        min_ram: 600,
        slow: "the model runs below 6 tok/s",
        low_ram: "free memory fell below 600 MB",
    },
    Policy {
        min_tok: 7.0,
        min_ram: 700,
        slow: "the model runs below 7 tok/s",
        low_ram: "free memory fell below 700 MB",
    },
];

/// First heat band: cut threads. The notice quotes this number.
const WARM_TEMP_C: f32 = 75.0;
/// Second band: one tier down. Still short of a full stop.
const HOT_TEMP_C: f32 = 80.0;
const MAX_TEMP_C: f32 = 85.0;
const LOW_BATTERY_PERCENT: u8 = 20;
/// A drop counts as pressure only from a rate that was actually quick. Half of
/// a 6 tok/s reading is noise, not a hot laptop.
const CLEAR_DROP_FROM: f32 = 8.0;
/// A conversation keeps the model resident. After this with no local reply,
/// the engine unloads and the next message pays one load.
pub const IDLE_AFTER: Duration = Duration::from_secs(5 * 60);
/// Reading the ACPI zone spawns PowerShell, so one reading serves every caller
/// for a minute. A missing zone is remembered for the session: many laptops do
/// not expose one at all.
const TEMP_TTL: Duration = Duration::from_secs(60);
static TEMP: StdMutex<Option<(Instant, Option<f32>)>> = StdMutex::new(None);

/// The policy for a tier. An unknown tier (above T4) takes T4, so a probe that
/// grows past the catalog cannot panic on an index.
fn policy(tier: u8) -> &'static Policy {
    &POLICIES[tier.min(4) as usize]
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Sample {
    /// Measured on the last streamed reply, not estimated.
    pub tok_per_s: Option<f32>,
    pub free_ram_mb: Option<u64>,
    pub battery_percent: Option<u8>,
    pub on_ac: bool,
    pub temp_c: Option<f32>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Notice {
    /// `downgrade` or `pause`.
    pub kind: String,
    pub text: String,
    pub at: u64,
}

#[derive(Default)]
pub struct Governor {
    pub sample: Sample,
    /// Last verdict, so one condition acts once instead of every tick.
    last: Option<&'static str>,
    /// Decode rate before the latest reply, for the no-sensor pressure check.
    prior_tok: Option<f32>,
    pub notice: Option<Notice>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Hold,
    /// Half the threads on the next start. The engine is stopped so the hotter
    /// count does not keep running.
    Ease(&'static str),
    Pause(&'static str),
    Downgrade(&'static str),
}

impl Action {
    fn key(self) -> &'static str {
        match self {
            Action::Hold => "hold",
            Action::Ease(_) => "ease",
            Action::Pause(_) => "pause",
            Action::Downgrade(_) => "downgrade",
        }
    }

    /// Heat, or the no-sensor stand-in for heat. Battery and a slow model do not.
    fn cools(self) -> bool {
        match self {
            Action::Ease(_) => true,
            Action::Pause(reason) => reason.contains("85"),
            Action::Downgrade(reason) => reason.contains("80"),
            Action::Hold => false,
        }
    }
}

/// Pure policy, unit-tested below. Order matters: a hotter band wins, so 86 °C
/// pauses instead of merely cutting threads. `prior_tok` is the decode rate
/// before the latest reply; it matters only when `temp_c` is missing.
pub fn decide(sample: &Sample, tier: u8, prior_tok: Option<f32>) -> Action {
    if let Some(temp) = sample.temp_c {
        if temp > MAX_TEMP_C {
            return Action::Pause("the CPU passed 85 °C");
        }
        if temp > HOT_TEMP_C {
            return Action::Downgrade("the CPU passed 80 °C");
        }
        if temp > WARM_TEMP_C {
            return Action::Ease("the CPU passed 75 °C");
        }
    }

    if !sample.on_ac
        && let Some(battery) = sample.battery_percent
        && battery < LOW_BATTERY_PERCENT
    {
        return Action::Pause("battery dropped below 20 %");
    }

    let policy = policy(tier);

    if let Some(rate) = sample.tok_per_s
        && rate < policy.min_tok
    {
        return Action::Downgrade(policy.slow);
    }

    if let Some(free) = sample.free_ram_mb
        && free < policy.min_ram
    {
        return Action::Downgrade(policy.low_ram);
    }

    // No thermometer, and nothing else is wrong: a sharp slowdown is pressure.
    if sample.temp_c.is_none()
        && let (Some(prior), Some(rate)) = (prior_tok, sample.tok_per_s)
        && prior >= CLEAR_DROP_FROM
        && rate * 2.0 <= prior
    {
        return Action::Ease("decode fell to half the previous reading");
    }

    Action::Hold
}

pub fn start(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(INTERVAL_SECS)).await;
            tick(&app.state::<AppState>());
        }
    });
}

/// A fresh reading for the UI. Free memory and battery are cheap Win32 calls;
/// the thermal zone is cached for 60 s. It takes no app state so the caller can
/// run it on a blocking thread: the first thermal read spawns PowerShell.
pub fn live_sample() -> Sample {
    let mut sample = sys::sample();
    sample.temp_c = temp_c();
    sample
}

fn temp_c() -> Option<f32> {
    if let Ok(cache) = TEMP.lock()
        && let Some((at, value)) = *cache
        && (value.is_none() || at.elapsed() < TEMP_TTL)
    {
        return value;
    }

    let value = sys::temp_c();
    if let Ok(mut cache) = TEMP.lock() {
        *cache = Some((Instant::now(), value));
    }
    value
}

fn tick(state: &AppState) {
    let mut sample = sys::sample();
    sample.temp_c = temp_c();

    // Read the tier before taking the governor lock: the two locks are never
    // held together, so a slow engine call cannot stall the UI's sample.
    let tier = state
        .engine
        .lock()
        .map(|engine| engine.status().tier)
        .unwrap_or(1);

    let action = {
        let Ok(mut governor) = state.governor.lock() else {
            return;
        };
        // Speed only changes when a reply is streamed; carry the last measurement.
        sample.tok_per_s = governor.sample.tok_per_s;
        let action = decide(&sample, tier, governor.prior_tok);
        governor.sample = sample;
        if governor.last == Some(action.key()) {
            drop(governor);
            release_quiet(state);
            return;
        }
        governor.last = Some(action.key());
        action
    };

    match action {
        Action::Hold => {
            if let Ok(mut engine) = state.engine.lock() {
                engine.clear_thread_cap();
                if !engine.running() && engine.hold_is_cooling() {
                    engine.set_hold(crate::engine::Hold::Idle);
                }
            }
        }
        Action::Ease(reason) => {
            if llm::reply_busy() {
                // Let this reply finish. The next tick unloads if it is still hot.
                if let Ok(mut governor) = state.governor.lock() {
                    governor.last = None;
                }
            } else {
                match state.engine.lock().map(|mut engine| engine.ease_threads()) {
                    Ok(Ok(what)) => {
                        announce(
                            state,
                            "ease",
                            format!("{reason}. The next start uses {what}."),
                        );
                        forget_rate(state);
                    }
                    Ok(Err(why)) => {
                        // Already as cool as the thread cap allows. Keep the ease
                        // key so the next tick does not repeat the notice.
                        announce(
                            state,
                            "ease",
                            format!("{reason}, and the thread count is already cut ({why})."),
                        );
                    }
                    Err(_) => {
                        if let Ok(mut governor) = state.governor.lock() {
                            governor.last = Some(Action::Hold.key());
                        }
                    }
                }
            }
        }
        Action::Pause(reason) => {
            if let Ok(mut engine) = state.engine.lock() {
                engine.stop();
                engine.set_hold(if action.cools() {
                    crate::engine::Hold::Cooling
                } else {
                    crate::engine::Hold::Off
                });
            }
            announce(
                state,
                "pause",
                format!(
                    "{reason}. The engine was stopped so the machine stays usable; start it again when you are ready."
                ),
            );
            forget_rate(state);
        }
        Action::Downgrade(reason) => {
            let lowered = state
                .engine
                .lock()
                .map_err(|_| "engine state is poisoned".to_string())
                .and_then(|mut engine| engine.lower_tier());

            match lowered {
                Ok(what) => {
                    if action.cools()
                        && let Ok(mut engine) = state.engine.lock()
                    {
                        engine.set_hold(crate::engine::Hold::Cooling);
                    }
                    announce(
                        state,
                        "downgrade",
                        format!(
                            "{reason}, so NanoMind moved down a tier: {what}. Start the engine to load it."
                        ),
                    );
                    forget_rate(state);
                }
                Err(why) => {
                    // Nothing smaller to load: say so, and let the next tick retry
                    // instead of pretending the problem is gone.
                    if let Ok(mut governor) = state.governor.lock() {
                        governor.last = Some(Action::Hold.key());
                    }
                    announce(
                        state,
                        "pause",
                        format!(
                            "{reason}, and no smaller model is ready ({why}). Free some memory or install a smaller model."
                        ),
                    );
                    forget_rate(state);
                }
            }
        }
    }
    release_quiet(state);
}

/// Drop a model that has had no local reply for `IDLE_AFTER`. A reply in
/// flight keeps it resident so the next turn still hits the prompt cache.
fn release_quiet(state: &AppState) {
    if let Ok(mut engine) = state.engine.lock() {
        let _ = engine.release_if_idle(IDLE_AFTER, llm::reply_busy());
    }
}

fn announce(state: &AppState, kind: &str, text: String) {
    if let Ok(mut governor) = state.governor.lock() {
        governor.notice = Some(Notice {
            kind: kind.to_string(),
            text,
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|age| age.as_secs())
                .unwrap_or(0),
        });
    }
}

/// A stale rate would trigger the same downgrade again on the next model.
fn forget_rate(state: &AppState) {
    if let Ok(mut governor) = state.governor.lock() {
        governor.sample.tok_per_s = None;
        governor.prior_tok = None;
    }
}

/// Remember the rate this reply replaced, so a later tick can see a drop.
pub fn note_rate(governor: &mut Governor, rate: f32) {
    if let Some(previous) = governor.sample.tok_per_s {
        governor.prior_tok = Some(previous);
    }
    governor.sample.tok_per_s = Some(rate);
}

#[cfg(windows)]
mod sys {
    use super::Sample;

    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    pub fn sample() -> Sample {
        let (battery_percent, on_ac) = power();
        Sample {
            tok_per_s: None,
            free_ram_mb: free_ram_mb(),
            battery_percent,
            on_ac,
            temp_c: None,
        }
    }

    fn free_ram_mb() -> Option<u64> {
        // SAFETY: the struct is plain data and `dwLength` is set before the call.
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return None;
        }
        Some(status.ullAvailPhys / 1_048_576)
    }

    /// `(percent, on_ac)`. A desktop reports 255 for "no battery" and 255 for an
    /// unknown AC state, which both read as `None`/not charging.
    fn power() -> (Option<u8>, bool) {
        // SAFETY: plain data struct, filled by the call.
        let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return (None, false);
        }
        let percent = (status.BatteryLifePercent != 255).then_some(status.BatteryLifePercent);
        (percent, status.ACLineStatus == 1)
    }

    /// Tenths of Kelvin. ACPI reports that unit directly. The `_TZ.CPUZ`
    /// counter reports whole Kelvin, so a live reading is scaled by 10 and a
    /// zone stuck at 0 °C (273 K) is ignored. The caller stops asking after
    /// the first `None`.
    pub fn temp_c() -> Option<f32> {
        let script = r#"$t = Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty CurrentTemperature; if ($t) { [int]$t; exit }; $k = Get-CimInstance -Namespace root/cimv2 -ClassName Win32_PerfFormattedData_Counters_ThermalZoneInformation -ErrorAction SilentlyContinue | Where-Object { $_.Name -eq '\_TZ.CPUZ' } | Select-Object -ExpandProperty Temperature; if ($k -gt 273) { [int]([double]$k * 10) }"#;

        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ]);
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }

        let out = cmd.output().ok()?;
        if !out.status.success() {
            return None;
        }
        let tenths_kelvin: f32 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        if tenths_kelvin <= 0.0 {
            return None;
        }
        Some(tenths_kelvin / 10.0 - 273.15)
    }
}

#[cfg(not(windows))]
mod sys {
    use super::Sample;

    pub fn sample() -> Sample {
        Sample::default()
    }

    pub fn temp_c() -> Option<f32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Sample {
        Sample {
            tok_per_s: Some(35.0),
            free_ram_mb: Some(4096),
            battery_percent: Some(80),
            on_ac: false,
            temp_c: Some(60.0),
        }
    }

    #[test]
    fn a_healthy_machine_is_left_alone() {
        assert_eq!(decide(&healthy(), 1, None), Action::Hold);
    }

    #[test]
    fn warmth_cuts_threads_before_a_tier_drop_or_a_pause() {
        let warm = Sample {
            temp_c: Some(76.0),
            tok_per_s: Some(1.0),
            ..healthy()
        };
        match decide(&warm, 1, None) {
            Action::Ease(reason) => assert!(reason.contains("75")),
            other => panic!("expected ease, got {other:?}"),
        }

        let hot = Sample {
            temp_c: Some(81.0),
            ..healthy()
        };
        match decide(&hot, 1, None) {
            Action::Downgrade(reason) => assert!(reason.contains("80")),
            other => panic!("expected downgrade, got {other:?}"),
        }
    }

    #[test]
    fn heat_pauses_before_anything_else() {
        let sample = Sample {
            temp_c: Some(91.0),
            tok_per_s: Some(1.0),
            ..healthy()
        };
        assert!(matches!(decide(&sample, 1, None), Action::Pause(_)));
    }

    #[test]
    fn low_battery_pauses_on_battery_only() {
        let sample = Sample {
            battery_percent: Some(12),
            on_ac: false,
            ..healthy()
        };
        assert!(matches!(decide(&sample, 1, None), Action::Pause(_)));

        let plugged = Sample {
            on_ac: true,
            ..sample
        };
        assert_eq!(decide(&plugged, 1, None), Action::Hold);
    }

    #[test]
    fn slow_generation_downgrades() {
        // T1 thresholds: 4.0 tok/s; 3.9 < 4.0 triggers a downgrade.
        let sample = Sample {
            tok_per_s: Some(3.9),
            ..healthy()
        };
        assert!(matches!(decide(&sample, 1, None), Action::Downgrade(_)));
    }

    #[test]
    fn low_memory_downgrades() {
        // T1 thresholds: 400 MB RAM; 399 < 400 triggers a downgrade.
        let sample = Sample {
            free_ram_mb: Some(399),
            ..healthy()
        };
        assert!(matches!(decide(&sample, 1, None), Action::Downgrade(_)));
    }

    /// A T1 machine is judged by T1 numbers, not by a bigger tier's. A rate of
    /// 3.5 tok/s is too slow at T1 (below 4) but fine at T4 (above 7? no: 3.5
    /// is below every tier) — so use 4.5: slow at T2, fine at T1.
    #[test]
    fn thresholds_follow_the_machine_tier() {
        let sample = Sample {
            tok_per_s: Some(4.5),
            ..healthy()
        };
        assert_eq!(decide(&sample, 1, None), Action::Hold);
        assert!(matches!(decide(&sample, 2, None), Action::Downgrade(_)));

        let low_mem = Sample {
            free_ram_mb: Some(450),
            ..healthy()
        };
        // 450 MB is enough at T0/T1 but too little on a T2 machine.
        assert_eq!(decide(&low_mem, 1, None), Action::Hold);
        assert!(matches!(decide(&low_mem, 2, None), Action::Downgrade(_)));
    }

    #[test]
    fn an_unknown_tier_takes_the_largest_policy_without_panicking() {
        assert_eq!(decide(&healthy(), 9, None), Action::Hold);
        assert_eq!(decide(&healthy(), 255, None), Action::Hold);
    }

    /// Proves the real Win32 call answers on a Windows machine, not just the
    /// policy. Memory and battery are read on this host, not synthesised.
    #[cfg(windows)]
    #[test]
    fn the_host_reports_free_memory() {
        let sample = sys::sample();
        assert!(sample.free_ram_mb.is_some(), "GlobalMemoryStatusEx failed");
        assert!(sample.free_ram_mb.unwrap_or(0) > 0);
    }

    #[test]
    fn a_missing_sensor_treats_a_halved_decode_rate_as_pressure() {
        let dropped = Sample {
            temp_c: None,
            tok_per_s: Some(14.0),
            ..healthy()
        };
        match decide(&dropped, 1, Some(30.0)) {
            Action::Ease(reason) => assert!(reason.contains("half")),
            other => panic!("expected ease, got {other:?}"),
        }

        // A sensor that still reads cool wins over the slowdown.
        let cool = Sample {
            temp_c: Some(60.0),
            tok_per_s: Some(14.0),
            ..healthy()
        };
        assert_eq!(decide(&cool, 1, Some(30.0)), Action::Hold);

        // Not a clear drop.
        assert_eq!(decide(&dropped, 1, Some(20.0)), Action::Hold);

        // Below the tier floor, the existing downgrade still wins.
        let slow = Sample {
            tok_per_s: Some(3.9),
            ..dropped
        };
        assert!(matches!(decide(&slow, 1, Some(30.0)), Action::Downgrade(_)));
    }

    #[test]
    fn only_heat_reads_as_cooling() {
        assert!(Action::Ease("the CPU passed 75 °C").cools());
        assert!(Action::Pause("the CPU passed 85 °C").cools());
        assert!(Action::Downgrade("the CPU passed 80 °C").cools());
        assert!(!Action::Pause("battery dropped below 20 %").cools());
        assert!(!Action::Downgrade("the model runs below 4 tok/s").cools());
        assert!(!Action::Hold.cools());
    }

    #[test]
    fn unknown_measurements_never_trigger() {
        let sample = Sample {
            tok_per_s: None,
            free_ram_mb: None,
            battery_percent: None,
            on_ac: false,
            temp_c: None,
        };
        assert_eq!(decide(&sample, 1, None), Action::Hold);
    }
}
