//! WAV to OGG (F3): the Assets panel converts a game's sounds so the
//! web build downloads a fraction of the bytes. hound reads the WAV
//! (8, 16, 24 or 32-bit integers, or 32-bit floats, any channel count
//! the encoder takes), libvorbis (through `vorbis_rs`) writes it.

use std::num::{NonZeroU8, NonZeroU32};
use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};

/// The encoder's quality, -0.1 (smallest) to 1.0 (best): 0.4 is about
/// 128 kbit/s for stereo music and transparent for game sounds.
pub const QUALITY: f32 = 0.4;

/// Samples handed to the encoder at a time, per channel.
const BLOCK: usize = 4096;

/// `wav` (a whole `.wav` file) as an Ogg Vorbis file. `Err` says why
/// not: not a WAV, an encoding hound can't read, or the encoder failed.
pub fn wav_to_ogg(wav: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader = hound::WavReader::new(std::io::Cursor::new(wav))
        .map_err(|e| format!("not a WAV file: {e}"))?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels);
    let rate = NonZeroU32::new(spec.sample_rate).ok_or("a sample rate of 0")?;
    let count = NonZeroU8::new(u8::try_from(spec.channels).map_err(|_| "too many channels")?)
        .ok_or("no channels")?;
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 * scale))
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?
        }
    };
    let mut out = Vec::new();
    let mut encoder = VorbisEncoderBuilder::new(rate, count, &mut out)
        .map_err(|e| e.to_string())?
        .bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr {
            target_quality: QUALITY,
        })
        .build()
        .map_err(|e| e.to_string())?;
    // The encoder takes one slice per channel (planar).
    for frames in samples.chunks(BLOCK * channels) {
        let planar: Vec<Vec<f32>> = (0..channels)
            .map(|c| frames.iter().skip(c).step_by(channels).copied().collect())
            .collect();
        encoder
            .encode_audio_block(&planar)
            .map_err(|e| e.to_string())?;
    }
    encoder.finish().map_err(|e| e.to_string())?;
    Ok(out)
}
