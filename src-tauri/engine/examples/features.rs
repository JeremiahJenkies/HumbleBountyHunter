//! Print what the analysis hears: cargo run --release --example features -- song.mp3 ...
fn main() {
    for f in std::env::args().skip(1) {
        let t = std::time::Instant::now();
        println!("{f}: {:?} ({} ms)", sonora_engine::features::analyse(f.as_ref()), t.elapsed().as_millis());
    }
}
