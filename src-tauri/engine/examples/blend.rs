//! What the blend planner and the chorus finder make of real files:
//! cargo run --release --example blend -- a.mp3 b.mp3
use sonora_engine::{blend, features};
fn main() {
    let f: Vec<_> = std::env::args().skip(1).map(std::path::PathBuf::from).collect();
    for p in &f {
        let t = std::time::Instant::now();
        let x = features::analyse(p).unwrap();
        let bpm = x.and_then(|x| x.bpm).map(f64::from);
        let t1 = std::time::Instant::now();
        println!("{}: {bpm:?} bpm, main part {:?} ({:?} + {:?})", p.file_name().unwrap().to_string_lossy(), features::main_part(p, 30.0, bpm).unwrap(), t1 - t, t1.elapsed());
    }
    for w in f.windows(2) {
        let b = |p| features::analyse(p).unwrap().and_then(|x| x.bpm).map(f64::from);
        let bpm = b(&w[0]).zip(b(&w[1]));
        let t = std::time::Instant::now();
        println!("{:?} in {:?}", blend::plan(&w[0], &w[1], blend::Options { secs: 8.0, bpm, ..Default::default() }).unwrap(), t.elapsed());
    }
}
