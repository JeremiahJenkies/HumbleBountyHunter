//! Audio output through the operating system mixer (WASAPI shared mode on Windows), so the
//! processed music is part of normal system audio and is captured by tools such as
//! NVIDIA ShadowPlay / the NVIDIA app.

use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample, Stream, StreamConfig};
use crossbeam_channel::Sender;
use parking_lot::Mutex;

use crate::renderer::Renderer;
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

pub fn open(
    name: Option<&str>,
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
    let sup = device
        .default_output_config()
        .map_err(|e| EngineError::Device(e.to_string()))?;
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
    // Pre-allocated so the callback never allocates for normal buffer sizes.
    let mut stereo: Vec<f32> = vec![0.0; 8192];
    device
        .build_output_stream(
            config.clone(),
            move |data: &mut [T], _| {
                let frames = data.len() / channels.max(1);
                if stereo.len() < frames * 2 {
                    stereo.resize(frames * 2, 0.0);
                }
                let buf = &mut stereo[..frames * 2];
                match renderer.try_lock() {
                    Some(mut r) => r.render(buf),
                    None => buf.fill(0.0),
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
            },
            move |err| {
                log::error!("audio stream error: {err}");
                let _ = lost.try_send(());
            },
            None,
        )
        .map_err(|e| EngineError::Device(e.to_string()))
}
