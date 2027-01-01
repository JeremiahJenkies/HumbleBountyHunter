//! Live memory and CPU use of the app, split into the Rust side (audio engine, library, tray)
//! and the interface (the WebView2 processes it starts), for Settings → Performance.

use std::collections::{HashMap, HashSet, VecDeque};

use parking_lot::Mutex;
use serde::Serialize;
use sysinfo::{Pid, ProcessesToUpdate, System};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resources {
    /// Working set of the app's own process (engine, library, tray), in MB.
    pub app_mb: f64,
    /// Working set of the interface's processes (WebView2 and its helpers), in MB.
    pub interface_mb: f64,
    pub interface_processes: usize,
    /// CPU use of all of them, as a share of the whole machine (0–100).
    pub cpu_percent: f64,
    /// False while tray-only playback has unloaded the interface.
    pub interface_loaded: bool,
}

static SYS: Mutex<Option<System>> = Mutex::new(None);

/// Forget the process list (a megabyte or so) when nobody is looking at it.
pub fn release() {
    *SYS.lock() = None;
}

/// Processes started (directly or indirectly) by `root`.
pub fn descendants(parents: &HashMap<u32, u32>, root: u32) -> HashSet<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&pid, &parent) in parents {
        children.entry(parent).or_default().push(pid);
    }
    let mut out = HashSet::new();
    let mut q = VecDeque::from([root]);
    while let Some(p) = q.pop_front() {
        for &c in children.get(&p).into_iter().flatten() {
            if c != root && out.insert(c) {
                q.push_back(c);
            }
        }
    }
    out
}

/// Measure now. CPU figures need two samples, so the first call reports 0 % CPU.
pub fn sample(interface_loaded: bool) -> Resources {
    let mut guard = SYS.lock();
    let sys = guard.get_or_insert_with(System::new);
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let me = std::process::id();
    let parents: HashMap<u32, u32> = sys.processes().iter().filter_map(|(pid, p)| p.parent().map(|pp| (pid.as_u32(), pp.as_u32()))).collect();
    let kids = descendants(&parents, me);
    let mb = |b: u64| b as f64 / 1_048_576.0;
    let own = sys.process(Pid::from_u32(me));
    let app_mb = own.map(|p| mb(p.memory())).unwrap_or(0.0);
    let mut cpu = own.map(|p| p.cpu_usage() as f64).unwrap_or(0.0);
    let mut interface = 0u64;
    for pid in &kids {
        if let Some(p) = sys.process(Pid::from_u32(*pid)) {
            interface += p.memory();
            cpu += p.cpu_usage() as f64;
        }
    }
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    Resources { app_mb, interface_mb: mb(interface), interface_processes: kids.len(), cpu_percent: (cpu / cores).clamp(0.0, 100.0), interface_loaded }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_whole_process_tree() {
        // 10 is the app; 11 is WebView2's browser process with three helpers; 20 is unrelated.
        let parents = HashMap::from([(11, 10), (12, 11), (13, 11), (14, 12), (20, 1), (21, 20)]);
        let mut d: Vec<u32> = descendants(&parents, 10).into_iter().collect();
        d.sort();
        assert_eq!(d, vec![11, 12, 13, 14]);
    }

    #[test]
    fn measures_this_process() {
        let r = sample(true);
        assert!(r.app_mb > 1.0, "{r:?}");
        assert!(r.cpu_percent >= 0.0);
    }
}
