//! Phase 1: host environment detection (OS, CPU, memory).
//!
//! All facts come from `std` and `sysinfo`; nothing is inferred from model
//! names and no network calls are made here.

use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

use crate::model::EnvironmentInfo;

/// Detect the current host environment.
pub fn detect_environment() -> EnvironmentInfo {
    let sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_memory(MemoryRefreshKind::everything())
            .with_cpu(CpuRefreshKind::everything()),
    );

    let logical = sys.cpus().len();
    let physical = System::physical_core_count();

    EnvironmentInfo {
        os: std::env::consts::OS.to_string(),
        os_version: System::os_version(),
        arch: std::env::consts::ARCH.to_string(),
        // sysinfo reports bytes for total/available memory.
        logical_cpu_cores: if logical > 0 {
            logical
        } else {
            num_cpus_fallback()
        },
        physical_cpu_cores: physical,
        total_memory_bytes: sys.total_memory(),
        available_memory_bytes: sys.available_memory(),
    }
}

/// Last-resort core count if sysinfo returns an empty list.
fn num_cpus_fallback() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

/// Format a byte count as a human-readable binary unit string.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_sane_environment() {
        let env = detect_environment();
        assert!(!env.os.is_empty());
        assert!(!env.arch.is_empty());
        assert!(env.logical_cpu_cores >= 1);
        // Any machine running Ollama has some memory; CI containers report > 0.
        assert!(env.total_memory_bytes > 0);
    }

    #[test]
    fn byte_formatting_scales() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1024), "1.0 KiB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MiB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.0 GiB");
    }
}
