//! Audio output through the operating system mixer (WASAPI shared mode on Windows), so the
//! processed music is part of normal system audio and is captured by tools such as
//! NVIDIA ShadowPlay / the NVIDIA app.

use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample, Stream, StreamConfig};
use crossbeam_channel::Sender;
use parking_lot::Mutex;

use std::sync::atomic::Ordering::Relaxed;

use crate::renderer::Renderer;

/// Set flush-to-zero / denormals-are-zero on this thread so decaying filter and reverb tails
/// never fall into slow denormal arithmetic (a classic source of audio-thread CPU spikes).
#[inline]
fn flush_denormals() {
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    unsafe {
        use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
        _mm_setcsr(_mm_getcsr() | 0x8040);
    }
    // Apple silicon: the FZ bit of the floating-point control register does both.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let mut fpcr: u64;
        std::arch::asm!("mrs {}, fpcr", out(reg) fpcr, options(nomem, nostack));
        fpcr |= 1 << 24;
        std::arch::asm!("msr fpcr, {}", in(reg) fpcr, options(nomem, nostack));
    }
}
use crate::EngineError;

pub struct Output {
    _stream: Stream,
    pub device_name: String,
    pub rate: u32,
}

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| "Unknown device".into())
}

/// Names of every output device, default first.
pub fn list_devices() -> Vec<String> {
    let host = cpal::default_host();
    let default = host.default_output_device().map(|d| device_name(&d));
    let mut names: Vec<String> = host
        .output_devices()
        .map(|it| it.map(|d| device_name(&d)).collect())
        .unwrap_or_default();
    names.dedup();
    if let Some(def) = default {
        names.retain(|n| n != &def);
        names.insert(0, def);
    }
    names
}

/// Open `name` (or the default device). With `rate_pref`, ask for that sample rate when the
/// device supports it (native-rate output: no resampling); otherwise use the device's own rate.
pub fn open(
    name: Option<&str>,
    rate_pref: Option<u32>,
    renderer: Arc<Mutex<Renderer>>,
    lost: Sender<()>,
) -> Result<Output, EngineError> {
    let host = cpal::default_host();
    let device = match name {
        Some(n) => host
            .output_devices()
            .map_err(|e| EngineError::Device(e.to_string()))?
            .find(|d| device_name(d) == n)
            .or_else(|| host.default_output_device()),
        None => host.default_output_device(),
    }
    .ok_or_else(|| EngineError::Device("no audio output device".into()))?;
    let dname = device_name(&device);
    let default = device
        .default_output_config()
        .map_err(|e| EngineError::Device(e.to_string()))?;
    if let Some(want) = rate_pref.filter(|&r| r != default.sample_rate()) {
        let pick = device.supported_output_configs().ok().and_then(|ranges| {
            ranges
                .filter(|r| r.channels() >= 1 && r.min_sample_rate() <= want && want <= r.max_sample_rate())
                .max_by_key(|r| (r.sample_format() == default.sample_format(), r.channels() == default.channels()))
        });
        if let Some(range) = pick {
            let cfg = range.with_sample_rate(want);
            match start(&device, cfg, dname.clone(), renderer.clone(), lost.clone()) {
                Ok(o) => return Ok(o),
                Err(e) => log::warn!("native rate {want} Hz refused ({e}); using device rate"),
            }
        }
    }
    start(&device, default, dname, renderer, lost)
}

fn start(
    device: &cpal::Device,
    sup: cpal::SupportedStreamConfig,
    dname: String,
    renderer: Arc<Mutex<Renderer>>,
    lost: Sender<()>,
) -> Result<Output, EngineError> {
    let device = device.clone();
    let rate = sup.sample_rate();
    let channels = sup.channels() as usize;
    let config = StreamConfig {
        channels: sup.channels(),
        sample_rate: rate,
        buffer_size: cpal::BufferSize::Default,
    };
    renderer.lock().set_out_rate(rate);

    let stream = match sup.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, channels, renderer, lost),
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, channels, renderer, lost),
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, channels, renderer, lost),
        cpal::SampleFormat::I32 => build::<i32>(&device, &config, channels, renderer, lost),
        other => return Err(EngineError::Device(format!("unsupported sample format {other:?}"))),
    }?;
    stream.play().map_err(|e| EngineError::Device(e.to_string()))?;
    Ok(Output { _stream: stream, device_name: dname, rate })
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: usize,
    renderer: Arc<Mutex<Renderer>>,
    lost: Sender<()>,
) -> Result<Stream, EngineError>
where
    T: SizedSample + FromSample<f32>,
{
    // Pre-allocated so the callback never allocates (covers buffers up to 16384 frames).
    let mut stereo: Vec<f32> = vec![0.0; 32768];
    let shared = renderer.lock().shared();
    let rate = config.sample_rate as f64;
    device
        .build_output_stream(
            config.clone(),
            move |data: &mut [T], _| {
                flush_denormals();
                let started = std::time::Instant::now();
                let frames = data.len() / channels.max(1);
                if stereo.len() < frames * 2 {
                    // Only reachable with a driver buffer above 16384 frames.
                    stereo.resize(frames * 2, 0.0);
                }
                let buf = &mut stereo[..frames * 2];
                // The control side only locks the renderer while no stream is running (device
                // open/switch), so this never contends during playback. If it ever does, play
                // silence for one buffer rather than wait, and count it.
                match renderer.try_lock() {
                    Some(mut r) => r.render(buf),
                    None => {
                        buf.fill(0.0);
                        shared.diag.missed_callbacks.fetch_add(1, Relaxed);
                    }
                }
                for (f, out) in data.chunks_exact_mut(channels.max(1)).enumerate() {
                    let (l, r) = (buf[f * 2], buf[f * 2 + 1]);
                    match out.len() {
                        1 => out[0] = T::from_sample((l + r) * 0.5),
                        _ => {
                            out[0] = T::from_sample(l);
                            out[1] = T::from_sample(r);
                            for s in out.iter_mut().skip(2) {
                                *s = T::from_sample(0.0);
                            }
                        }
                    }
                }
                // Real-time load: render time / buffer duration.
                let budget = frames as f64 / rate;
                if budget > 0.0 {
                    let load = (started.elapsed().as_secs_f64() / budget) as f32;
                    let d = &shared.diag;
                    d.callbacks.fetch_add(1, Relaxed);
                    if load > d.peak_load.get() {
                        d.peak_load.set(load);
                    }
                    d.avg_load.set(d.avg_load.get() * 0.98 + load * 0.02);
                }
            },
            move |err| {
                if must_reopen(err.kind()) {
                    log::error!("audio stream error: {err}");
                    let _ = lost.try_send(());
                } else {
                    log::debug!("audio stream: {err}");
                }
            },
            None,
        )
        .map_err(|e| EngineError::Device(e.to_string()))
}

/// Whether the sound device has to be opened again. After a hiccup the stream simply carries on, and
/// reopening it would turn a tiny gap into one you can hear.
fn must_reopen(kind: cpal::ErrorKind) -> bool {
    !matches!(kind, cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied)
}

#[cfg(test)]
mod tests {
    use super::must_reopen;
    use cpal::ErrorKind::*;

    #[test]
    fn a_hiccup_does_not_reopen_the_device() {
        assert!(!must_reopen(Xrun) && !must_reopen(RealtimeDenied));
        assert!(must_reopen(DeviceNotAvailable) && must_reopen(StreamInvalidated) && must_reopen(DeviceChanged));
    }
}
