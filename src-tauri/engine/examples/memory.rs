//! Memory benchmark for the audio engine: live heap bytes at each stage of playback.
//! Run: `cargo run --release --example memory [file]` (defaults to the test tone).
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use sonora_engine::{measure_loudness, waveform_overview, LoadRequest, OfflinePlayer};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let now = LIVE.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(now, Relaxed);
        CALLS.fetch_add(1, Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        System.dealloc(p, l)
    }
}
#[global_allocator]
static A: Counting = Counting;

fn row(name: &str) {
    let kb = |b: usize| b as f64 / 1024.0;
    println!("{name:<44} {:>9.0} KB live {:>9.0} KB peak {:>8} allocations", kb(LIVE.load(Relaxed)), kb(PEAK.load(Relaxed)), CALLS.swap(0, Relaxed));
    PEAK.store(LIVE.load(Relaxed), Relaxed);
}

fn main() {
    let file = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"));
    row("start");
    let mut p = OfflinePlayer::new(48_000);
    row("engine idle");
    let mut out = vec![0f32; 960];
    let load = |p: &OfflinePlayer| p.load(LoadRequest { path: file.clone(), track: 1, start_secs: 0.0, locked: false, autoplay: true, loudness: Some(-14.0) });
    let run = |p: &mut OfflinePlayer, out: &mut Vec<f32>, secs: f32| for _ in 0..(secs * 100.0) as usize { p.render(out) };
    load(&p);
    run(&mut p, &mut out, 1.0);
    std::thread::sleep(std::time::Duration::from_millis(300));
    row("playing at 1.00x");
    run(&mut p, &mut out, 1.0);
    row("playing, next second (steady state)");
    p.params.set_speed(0.8);
    run(&mut p, &mut out, 1.0);
    row("slowed 0.80x, key kept");
    p.params.set_by_name("delayMix", 0.4);
    p.params.set_by_name("reverbMix", 0.4);
    p.params.set_by_name("reverseMix", 0.4);
    p.params.set_by_name("modKind", 1.0);
    run(&mut p, &mut out, 1.0);
    row("with echo, reverb, reverse and chorus");
    p.stop();
    run(&mut p, &mut out, 0.5);
    std::thread::sleep(std::time::Duration::from_millis(200));
    row("stopped");
    drop(p);
    std::thread::sleep(std::time::Duration::from_millis(200));
    row("engine closed");
    let _ = measure_loudness(&file);
    row("loudness of a whole file");
    let _ = waveform_overview(&file, 600);
    row("waveform of a whole file");
}
