//! Artwork thumbnails and colours.
//!
//! Lists and grids show covers at 40–200 px, but embedded artwork is often 1000–3000 px: the
//! WebView decodes each one at full size (a 3000 px cover is ~36 MB of pixels) and scrolling
//! stutters. The `thumb:` protocol serves small JPEGs instead, generated once off the UI thread
//! and cached on disk, keyed by the source file's path, size and modification time.
//!
//! The same decoded image gives the cover's colours for the Now Playing backdrop.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageReader};
use parking_lot::Mutex;
use serde::Serialize;
use tauri::http::{Request, Response};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder, Wry};

/// Sizes the UI may ask for; requests are rounded up to one of these.
pub const SIZES: [u32; 4] = [96, 192, 384, 768];
const IMAGE_EXT: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];

fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXT.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn cache_key(src: &Path, size: u32) -> Option<String> {
    let meta = std::fs::metadata(src).ok()?;
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let mut h = blake3::Hasher::new();
    h.update(src.to_string_lossy().as_bytes());
    h.update(&meta.len().to_le_bytes());
    h.update(&mtime.to_le_bytes());
    h.update(&size.to_le_bytes());
    Some(h.finalize().to_hex()[..24].to_string())
}

fn open(src: &Path) -> Result<DynamicImage, String> {
    ImageReader::open(src)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())
}

fn encode_jpeg(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86);
    img.to_rgb8().write_with_encoder(enc).map_err(|e| e.to_string())?;
    Ok(out)
}

/// A cached thumbnail no larger than `size` on its longest side (never upscaled).
pub fn thumbnail(cache_dir: &Path, src: &Path, size: u32) -> Result<Vec<u8>, String> {
    if !is_image(src) {
        return Err("not an image".into());
    }
    let size = SIZES.iter().copied().find(|&s| s >= size).unwrap_or(SIZES[SIZES.len() - 1]);
    let key = cache_key(src, size).ok_or("missing file")?;
    let dir = cache_dir.join("thumbs");
    let dst = dir.join(format!("{key}.jpg"));
    if let Ok(b) = std::fs::read(&dst) {
        return Ok(b);
    }
    let img = open(src)?;
    let (w, h) = img.dimensions();
    let small = if w <= size && h <= size { img } else { img.resize(size, size, FilterType::Triangle) };
    let bytes = encode_jpeg(&small)?;
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join(format!("{key}.tmp"));
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &dst);
    }
    Ok(bytes)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `thumb://localhost/<encoded path>?s=<px>` (on Windows `http://thumb.localhost/...`).
pub fn parse_request(uri: &str) -> Option<(PathBuf, u32)> {
    let url = url::Url::parse(uri).ok()?;
    let path = percent_decode(url.path().trim_start_matches('/'));
    let size = url.query_pairs().find(|(k, _)| k == "s").and_then(|(_, v)| v.parse().ok()).unwrap_or(192);
    if path.is_empty() {
        return None;
    }
    Some((PathBuf::from(path), size))
}

/// Only a few thumbnails are generated at once, so a screen of new covers can't flood the CPU.
static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

pub fn protocol(ctx: UriSchemeContext<'_, Wry>, req: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let cache = ctx.app_handle().path().app_cache_dir().unwrap_or_else(|_| std::env::temp_dir());
    let uri = req.uri().to_string();
    tauri::async_runtime::spawn(async move {
        let _permit = LIMIT.acquire().await;
        let res = tauri::async_runtime::spawn_blocking(move || {
            let (src, size) = parse_request(&uri).ok_or_else(|| "bad request".to_string())?;
            thumbnail(&cache, &src, size)
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        let resp = match res {
            Ok(bytes) => Response::builder()
                .status(200)
                .header("Content-Type", "image/jpeg")
                .header("Cache-Control", "max-age=31536000, immutable")
                .header("Access-Control-Allow-Origin", "*")
                .body(bytes),
            Err(_) => Response::builder().status(404).header("Access-Control-Allow-Origin", "*").body(Vec::new()),
        };
        if let Ok(r) = resp {
            responder.respond(r);
        }
    });
}

// ------------------------------------------------------------------ colours

/// Colours of a cover for the Now Playing backdrop: two vivid accents and a deep base.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Palette {
    pub primary: [u8; 3],
    pub secondary: [u8; 3],
    pub base: [u8; 3],
    /// Mean brightness 0–1 (lets the UI keep text readable on light covers).
    pub luma: f32,
}

fn hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d < 1e-6 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (if h < 0.0 { h + 360.0 } else { h }, if max > 0.0 { d / max } else { 0.0 }, max)
}

pub fn palette_of(img: &DynamicImage) -> Palette {
    let small = img.resize_exact(48, 48, FilterType::Triangle).to_rgb8();
    // Hue histogram weighted by how vivid each pixel is.
    let mut bins = [(0f32, [0f32; 3]); 18];
    let (mut sum, mut luma) = ([0f32; 3], 0f32);
    let n = (small.width() * small.height()) as f32;
    for p in small.pixels() {
        let [r, g, b] = p.0.map(|v| v as f32 / 255.0);
        sum[0] += r;
        sum[1] += g;
        sum[2] += b;
        luma += 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let (h, s, v) = hsv(r, g, b);
        let w = s * s * v * (1.0 - (v - 0.65).abs()).max(0.05);
        if s > 0.18 && v > 0.18 {
            let i = ((h / 20.0) as usize).min(17);
            bins[i].0 += w;
            bins[i].1[0] += r * w;
            bins[i].1[1] += g * w;
            bins[i].1[2] += b * w;
        }
    }
    let avg = sum.map(|v| v / n);
    let colour = |i: usize| {
        let (w, c) = bins[i];
        c.map(|v| ((v / w).clamp(0.0, 1.0) * 255.0) as u8)
    };
    let mut order: Vec<usize> = (0..18).filter(|&i| bins[i].0 > 0.0).collect();
    order.sort_by(|a, b| bins[*b].0.total_cmp(&bins[*a].0));
    let fallback = avg.map(|v| (v * 255.0) as u8);
    let primary = order.first().map(|&i| colour(i)).unwrap_or(fallback);
    // Second accent: the strongest hue at least 40° away from the first, else a lighter first.
    let secondary = order
        .iter()
        .skip(1)
        .find(|&&i| {
            let d = (i as i32 - order[0] as i32).rem_euclid(18);
            d.min(18 - d) >= 2
        })
        .map(|&i| colour(i))
        .unwrap_or_else(|| primary.map(|v| (v as f32 * 0.6 + 255.0 * 0.25) as u8));
    let base = avg.map(|v| (v * 255.0 * 0.32) as u8);
    Palette { primary, secondary, base, luma: luma / n }
}

/// Colours of a cover image, cached in memory for the session.
pub fn palette(cache_dir: &Path, src: &Path) -> Option<Palette> {
    static CACHE: Mutex<Vec<(PathBuf, Palette)>> = Mutex::new(Vec::new());
    if let Some((_, p)) = CACHE.lock().iter().find(|(k, _)| k == src) {
        return Some(*p);
    }
    // Decode the small cached thumbnail when there is one (fast), else the image itself.
    let img = thumbnail(cache_dir, src, 192).ok().and_then(|b| image::load_from_memory(&b).ok()).or_else(|| open(src).ok())?;
    let p = palette_of(&img);
    let mut c = CACHE.lock();
    if c.len() > 256 {
        c.drain(..64);
    }
    c.push((src.to_path_buf(), p));
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_are_small_cached_and_never_upscaled() {
        let dir = std::env::temp_dir().join(format!("hbh-art-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("cover.png");
        let img = image::RgbImage::from_fn(1200, 1200, |x, y| image::Rgb([(x / 5) as u8, (y / 5) as u8, 180]));
        img.save(&src).unwrap();
        let a = thumbnail(&dir, &src, 150).unwrap();
        let t = image::load_from_memory(&a).unwrap();
        assert_eq!(t.dimensions(), (192, 192), "rounded up to the 192 bucket");
        assert!(a.len() < 40_000, "{} bytes", a.len());
        // Second call is served from the disk cache.
        assert_eq!(thumbnail(&dir, &src, 192).unwrap(), a);
        assert_eq!(std::fs::read_dir(dir.join("thumbs")).unwrap().count(), 1);
        // Small images are not upscaled.
        let tiny = dir.join("tiny.png");
        image::RgbImage::from_pixel(64, 64, image::Rgb([10, 20, 30])).save(&tiny).unwrap();
        let t = image::load_from_memory(&thumbnail(&dir, &tiny, 768).unwrap()).unwrap();
        assert_eq!(t.dimensions(), (64, 64));
        // Only images.
        assert!(thumbnail(&dir, &dir.join("song.mp3"), 96).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palette_finds_the_cover_colours() {
        // Mostly deep blue with a band of orange.
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(100, 100, |_, y| if y < 70 { image::Rgb([20, 60, 200]) } else { image::Rgb([240, 120, 20]) }));
        let p = palette_of(&img);
        assert!(p.primary[2] > 150 && p.primary[0] < 80, "primary {:?}", p.primary);
        assert!(p.secondary[0] > 180, "secondary {:?}", p.secondary);
        assert!(p.base.iter().all(|&v| v < 100));
    }

    #[test]
    fn parses_thumb_urls_on_every_platform() {
        let (p, s) = parse_request("http://thumb.localhost/C%3A%5CUsers%5Cme%5CMusic%5Ccover%20art.jpg?s=384").unwrap();
        assert_eq!(p, PathBuf::from("C:\\Users\\me\\Music\\cover art.jpg"));
        assert_eq!(s, 384);
        let (p, s) = parse_request("thumb://localhost/%2Fhome%2Fme%2Fa.png").unwrap();
        assert_eq!(p, PathBuf::from("/home/me/a.png"));
        assert_eq!(s, 192);
    }
}
