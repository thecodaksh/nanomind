//! Hardware probe, tier selection and the report the UI renders.
//!
//! Uses one PowerShell/CIM query rather than native WMI/DXGI bindings: it has no
//! crate-version churn, and the exact query can be run by hand to diagnose a
//! user's machine. See ADR-007.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Clone, Debug)]
pub struct Hardware {
    pub cpu: String,
    pub cores: u32,
    pub threads: u32,
    pub ram_gb: f32,
    pub gpu: Option<String>,
    pub npu: bool,
    pub avx2: bool,
    pub tier: u8,
    pub tier_name: String,
    pub backend: String,
    pub summary: String,
}

#[derive(Deserialize)]
struct Raw {
    ram: u64,
    cpu: String,
    cores: u32,
    threads: u32,
    gpus: Vec<String>,
    npus: Vec<String>,
}

/// Blocking; call once at startup, off the UI thread if it ever gets slow.
pub fn probe() -> Hardware {
    let raw = detect().unwrap_or_else(fallback);

    let ram_gb = raw.ram as f64 / 1_073_741_824.0;
    let avx2 = has_avx2();
    let gpu = raw
        .gpus
        .into_iter()
        .find(|g| !g.trim().is_empty() && !g.contains("Microsoft Basic"));

    let (tier, tier_name) = choose_tier(ram_gb, raw.cores, avx2);
    let backend = choose_backend(tier, gpu.is_some()).to_string();

    let summary = match &gpu {
        Some(g) => format!("{tier_name} · {:.1} GB · {}", ram_gb, short_gpu(g)),
        None => format!("{tier_name} · {:.1} GB · CPU only", ram_gb),
    };

    Hardware {
        cpu: raw.cpu,
        cores: raw.cores,
        threads: raw.threads,
        ram_gb: ((ram_gb * 10.0).round() / 10.0) as f32,
        gpu,
        npu: !raw.npus.is_empty(),
        avx2,
        tier,
        tier_name: tier_name.to_string(),
        backend,
        summary,
    }
}

/// Names are memory bands, not hardware claims. The probe decides the tier from
/// RAM, cores and AVX2 alone, so a name like "Integrated GPU" would assert a
/// GPU nobody checked; the detected GPU and the serving backend are reported in
/// their own fields (`gpu`, `backend`, `summary`).
fn choose_tier(ram_gb: f64, cores: u32, avx2: bool) -> (u8, &'static str) {
    // Without AVX2 the machine cannot use the fast CPU kernels, so it is pinned
    // to the smallest model regardless of how much RAM it has.
    if ram_gb < 6.0 || cores <= 2 || !avx2 {
        return (0, "Rescue");
    }
    if ram_gb < 12.0 {
        return (1, "Baseline");
    }
    if ram_gb < 24.0 {
        return (2, "Standard");
    }
    if ram_gb < 48.0 {
        return (3, "Large");
    }
    (4, "High-end")
}

fn choose_backend(tier: u8, has_gpu: bool) -> &'static str {
    if !has_gpu {
        return "cpu";
    }
    match tier {
        0 | 1 => "cpu",
        4 => "cuda",
        _ => "vulkan",
    }
}

fn short_gpu(name: &str) -> String {
    name.trim()
        .replace("Intel(R) ", "")
        .replace("NVIDIA GeForce ", "")
        .replace("AMD Radeon ", "Radeon ")
}

fn has_avx2() -> bool {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
    {
        false
    }
}

#[cfg(windows)]
fn detect() -> Option<Raw> {
    // The NPU filter must exclude HID/input devices: "Microsoft Input
    // Configuration Device" matches a naive pattern.
    let script = r#"$ErrorActionPreference='SilentlyContinue';
$cs = Get-CimInstance Win32_ComputerSystem;
$ci = Get-CimInstance Win32_Processor | Select-Object -First 1;
$vc = Get-CimInstance Win32_VideoController;
$pnp = Get-CimInstance Win32_PnPEntity | Where-Object { $_.Name -match 'AI Boost|Neural|NPU' -and $_.Name -notmatch 'Input|HID|USB|Audio' };
[pscustomobject]@{
  ram = [uint64]$cs.TotalPhysicalMemory;
  cpu = [string]$ci.Name;
  cores = [int]$ci.NumberOfCores;
  threads = [int]$ci.NumberOfLogicalProcessors;
  gpus = @($vc | ForEach-Object { [string]$_.Name });
  npus = @($pnp | ForEach-Object { [string]$_.Name })
} | ConvertTo-Json -Depth 4 -Compress"#;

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
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.trim()).ok()
}

#[cfg(not(windows))]
fn detect() -> Option<Raw> {
    None
}

fn fallback() -> Raw {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4);
    Raw {
        ram: 8 * 1_073_741_824,
        cpu: std::env::consts::ARCH.to_string(),
        cores: (threads / 2).max(1),
        threads,
        gpus: Vec::new(),
        npus: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::choose_tier;

    #[test]
    fn tiers_follow_memory_cores_and_kernels() {
        assert_eq!(choose_tier(4.0, 8, true), (0, "Rescue"));
        assert_eq!(choose_tier(16.0, 8, false), (0, "Rescue"));
        assert_eq!(choose_tier(16.0, 2, true), (0, "Rescue"));
        assert_eq!(choose_tier(8.0, 8, true), (1, "Baseline"));
        assert_eq!(choose_tier(15.5, 16, true), (2, "Standard"));
        assert_eq!(choose_tier(32.0, 16, true), (3, "Large"));
        assert_eq!(choose_tier(64.0, 32, true), (4, "High-end"));
    }

    #[test]
    fn tier_names_never_claim_a_gpu() {
        for ram in [4.0, 8.0, 16.0, 32.0, 64.0] {
            let (_, name) = choose_tier(ram, 16, true);
            assert!(!name.contains("GPU"), "tier name {name:?} claims a GPU");
        }
    }
}
