//! What this PC has: read once at start (and again on "Re-scan").

use crate::catalog::{Level, Need, Requirement};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

impl GpuVendor {
    pub fn from_id(id: u32) -> Self {
        match id {
            0x10DE => Self::Nvidia,
            0x1002 | 0x1022 => Self::Amd,
            0x8086 => Self::Intel,
            _ => Self::Other,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct Gpu {
    pub name: String,
    pub vendor_id: u32,
    pub vram_mb: u64,
    /// `None`: Direct3D 12 could not be asked.
    pub mesh_shaders: Option<bool>,
    /// e.g. 0x66 for shader model 6.6; `None`: unknown.
    pub shader_model: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct SystemInfo {
    pub os_name: String,
    pub is_windows: bool,
    pub windows_build: u32,
    pub cpu_name: String,
    pub cores: usize,
    pub avx2: bool,
    pub ram_mb: u64,
    /// Windows' commit limit: RAM + page file.
    pub commit_mb: u64,
    pub gpus: Vec<Gpu>,
    /// Free space where the projects get installed.
    pub disk_free_mb: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Pass,
    Warn,
    Fail,
    Unknown,
}

pub struct CheckResult {
    pub level: Level,
    pub verdict: Verdict,
    pub what: String,
    pub have: String,
}

impl SystemInfo {
    /// The card the projects will run on: the one with the most memory.
    pub fn gpu(&self) -> Option<&Gpu> {
        self.gpus.iter().max_by_key(|g| g.vram_mb)
    }
    pub fn gpu_vendor(&self) -> GpuVendor {
        self.gpu().map_or(GpuVendor::Other, |g| GpuVendor::from_id(g.vendor_id))
    }

    pub fn check(&self, r: &Requirement) -> CheckResult {
        let gb = |mb: u64| mb as f64 / 1024.0;
        let gpu = self.gpu();
        let name = gpu.map(|g| g.name.to_ascii_lowercase()).unwrap_or_default();
        let (ok, what, have): (Option<bool>, String, String) = match r.need {
            Need::Windows10Build(b) => (
                Some(self.is_windows && self.windows_build >= b),
                if b >= 22000 {
                    "Windows 11".into()
                } else if b >= 19045 {
                    "Windows 11, or Windows 10 22H2".into()
                } else {
                    "Windows 10 or 11 (64-bit)".into()
                },
                if self.is_windows {
                    format!("{} (build {})", self.os_name, self.windows_build)
                } else {
                    self.os_name.clone()
                },
            ),
            Need::Avx2 => (
                Some(self.avx2),
                "Processor with AVX2".into(),
                format!("{}{}", self.cpu_name, if self.avx2 { "" } else { " (no AVX2)" }),
            ),
            Need::MeshShaders => (
                gpu.and_then(|g| g.mesh_shaders),
                "Graphics card with mesh shaders (RTX 20 / RX 6000 or newer)".into(),
                match gpu.and_then(|g| g.mesh_shaders) {
                    Some(true) => "Supported".into(),
                    Some(false) => "Not supported by this card".into(),
                    None => "Could not ask Direct3D 12".into(),
                },
            ),
            Need::RamGb(n) => (
                // Windows reports a little less than the sticks hold.
                Some(gb(self.ram_mb) >= n as f64 - 1.5),
                format!("{n} GB of RAM"),
                format!("{:.0} GB", gb(self.ram_mb)),
            ),
            Need::VramGb(n) => (
                gpu.map(|g| gb(g.vram_mb) >= n as f64 - 0.75),
                format!("{n} GB of video memory"),
                gpu.map_or("No card found".into(), |g| format!("{:.0} GB", gb(g.vram_mb))),
            ),
            Need::CommitGb(n) => (
                Some(gb(self.commit_mb) >= n as f64 - 1.0),
                format!("RAM + page file of {n} GB (a system-managed page file is fine)"),
                format!("{:.0} GB", gb(self.commit_mb)),
            ),
            Need::NvidiaRtx => (
                gpu.map(|_| self.gpu_vendor() == GpuVendor::Nvidia && name.contains("rtx")),
                "NVIDIA GeForce RTX card".into(),
                gpu.map_or("No card found".into(), |g| g.name.clone()),
            ),
            Need::AmdRdna2 => {
                let rdna2 = self.gpu_vendor() == GpuVendor::Amd
                    && ["rx 6", "rx 7", "rx 9", "radeon pro w6", "radeon pro w7"]
                        .iter()
                        .any(|s| name.contains(s));
                (
                    gpu.map(|_| rdna2),
                    "AMD Radeon RX 6000 / 7000 / 9000".into(),
                    gpu.map_or("No card found".into(), |g| g.name.clone()),
                )
            }
            Need::DiskGb(n) => (
                self.disk_free_mb.map(|f| gb(f) >= n as f64),
                format!("{n} GB free disk space (an SSD)"),
                self.disk_free_mb.map_or("Unknown".into(), |f| format!("{:.0} GB free", gb(f))),
            ),
        };
        let verdict = match (ok, r.level) {
            (Some(true), _) => Verdict::Pass,
            (Some(false), Level::Required) => Verdict::Fail,
            (Some(false), Level::Recommended) => Verdict::Warn,
            (None, _) => Verdict::Unknown,
        };
        CheckResult { level: r.level, verdict, what, have }
    }

    /// The worst verdict over a project's requirements.
    pub fn overall(&self, reqs: &[Requirement]) -> Verdict {
        let mut worst = Verdict::Pass;
        for r in reqs {
            match self.check(r).verdict {
                Verdict::Fail => return Verdict::Fail,
                Verdict::Warn => worst = Verdict::Warn,
                Verdict::Unknown if worst == Verdict::Pass => worst = Verdict::Unknown,
                _ => {}
            }
        }
        worst
    }
}

pub fn scan(install_dir: &std::path::Path) -> SystemInfo {
    let mut s = SystemInfo {
        cores: std::thread::available_parallelism().map_or(1, |n| n.get()),
        ..Default::default()
    };
    #[cfg(target_arch = "x86_64")]
    {
        s.avx2 = std::arch::is_x86_feature_detected!("avx2");
    }
    platform::fill(&mut s, install_dir);
    s
}

#[cfg(windows)]
mod platform {
    use super::{Gpu, SystemInfo};
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::Win32::System::Registry::*;
    use windows::Win32::System::SystemInformation::*;
    use windows::core::{HSTRING, PCWSTR};

    fn reg_string(key: &str, value: &str) -> Option<String> {
        let mut buf = vec![0u16; 512];
        let mut len = (buf.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                &HSTRING::from(key),
                &HSTRING::from(value),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut len),
            )
        };
        if r != ERROR_SUCCESS {
            return None;
        }
        let n = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]).trim().to_string())
    }

    pub fn fill(s: &mut SystemInfo, install_dir: &std::path::Path) {
        s.is_windows = true;
        let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        s.windows_build = reg_string(nt, "CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
        let display = reg_string(nt, "DisplayVersion").unwrap_or_default();
        let family = if s.windows_build >= 22000 { "Windows 11" } else { "Windows 10" };
        s.os_name = format!("{family} {display}").trim().to_string();
        s.cpu_name = reg_string(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
            .unwrap_or_else(|| "Unknown processor".into());

        let mut mem = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
            s.ram_mb = mem.ullTotalPhys / (1024 * 1024);
            s.commit_mb = mem.ullTotalPageFile / (1024 * 1024);
        }

        let _ = std::fs::create_dir_all(install_dir);
        let mut free = 0u64;
        let path = HSTRING::from(install_dir.as_os_str());
        if unsafe { GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut free), None, None) }.is_ok() {
            s.disk_free_mb = Some(free / (1024 * 1024));
        }

        s.gpus = gpus();
    }

    fn gpus() -> Vec<Gpu> {
        let mut out = Vec::new();
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return out;
        };
        let mut i = 0;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(i) } {
            i += 1;
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            let mut gpu = Gpu {
                name: String::from_utf16_lossy(&desc.Description[..end]).trim().to_string(),
                vendor_id: desc.VendorId,
                vram_mb: desc.DedicatedVideoMemory as u64 / (1024 * 1024),
                ..Default::default()
            };
            let mut device: Option<ID3D12Device> = None;
            if unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device) }.is_ok()
                && let Some(device) = device
            {
                let mut o7 = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
                if unsafe {
                    device.CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS7,
                        (&mut o7 as *mut D3D12_FEATURE_DATA_D3D12_OPTIONS7).cast(),
                        std::mem::size_of_val(&o7) as u32,
                    )
                }
                .is_ok()
                {
                    gpu.mesh_shaders = Some(o7.MeshShaderTier.0 >= D3D12_MESH_SHADER_TIER_1.0);
                } else {
                    gpu.mesh_shaders = Some(false);
                }
                // Ask for the highest model, stepping down until the runtime knows it.
                for sm in [0x69, 0x68, 0x67, 0x66, 0x65, 0x64, 0x60] {
                    let mut d = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL(sm) };
                    if unsafe {
                        device.CheckFeatureSupport(
                            D3D12_FEATURE_SHADER_MODEL,
                            (&mut d as *mut D3D12_FEATURE_DATA_SHADER_MODEL).cast(),
                            std::mem::size_of_val(&d) as u32,
                        )
                    }
                    .is_ok()
                    {
                        gpu.shader_model = Some(d.HighestShaderModel.0 as u32);
                        break;
                    }
                }
            }
            // The same card can be listed twice (once per output); keep one.
            if !out.iter().any(|g: &Gpu| g.name == gpu.name && g.vram_mb == gpu.vram_mb) {
                out.push(gpu);
            }
        }
        out
    }
}

#[cfg(not(windows))]
mod platform {
    //! Only for previewing the window on a development machine: the projects
    //! themselves are Windows programs.
    use super::{Gpu, SystemInfo};

    pub fn fill(s: &mut SystemInfo, _install_dir: &std::path::Path) {
        s.os_name = std::env::consts::OS.to_string();
        s.cpu_name = std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|c| c.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string()))
            .unwrap_or_else(|| "Unknown processor".into());
        if let Ok(m) = std::fs::read_to_string("/proc/meminfo") {
            let kb = |k: &str| {
                m.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0)
            };
            s.ram_mb = kb("MemTotal:") / 1024;
            s.commit_mb = (kb("MemTotal:") + kb("SwapTotal:")) / 1024;
        }
        if std::env::var_os("PORTHUB_FAKE_GPU").is_some() {
            s.gpus.push(Gpu {
                name: "NVIDIA GeForce RTX 4070 (preview)".into(),
                vendor_id: 0x10DE,
                vram_mb: 12 * 1024,
                mesh_shaders: Some(true),
                shader_model: Some(0x68),
            });
        }
    }
}
