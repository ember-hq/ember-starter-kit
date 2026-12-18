//! WAV to OGG (F3): a converted sound decodes back to the same length,
//! channels and loudness, smaller.

use ember_editor::ogg::wav_to_ogg;
use vorbis_rs::VorbisDecoder;

/// A 0.5 s, 440 Hz tone as a WAV file.
fn tone(channels: u16, bits: u16, float: bool) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels,
        sample_rate: 44_100,
        bits_per_sample: bits,
        sample_format: if float {
            hound::SampleFormat::Float
        } else {
            hound::SampleFormat::Int
        },
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(&mut out, spec).unwrap();
    for i in 0..22_050 {
        let v = (i as f32 * 440.0 * std::f32::consts::TAU / 44_100.0).sin() * 0.5;
        for _ in 0..channels {
            if float {
                w.write_sample(v).unwrap();
            } else {
                let max = ((1i64 << (bits - 1)) - 1) as f32;
                w.write_sample((v * max) as i32).unwrap();
            }
        }
    }
    w.finalize().unwrap();
    out.into_inner()
}

/// Channels, frames and peak of an OGG file.
fn decode(ogg: &[u8]) -> (usize, usize, f32) {
    let mut d = VorbisDecoder::new(std::io::Cursor::new(ogg)).unwrap();
    let channels = usize::from(d.channels().get());
    let (mut frames, mut peak) = (0, 0.0f32);
    while let Some(block) = d.decode_audio_block().unwrap() {
        let s = block.samples();
        frames += s[0].len();
        for ch in s {
            peak = ch.iter().fold(peak, |p, v| p.max(v.abs()));
        }
    }
    (channels, frames, peak)
}

#[test]
fn a_wav_becomes_a_smaller_ogg_of_the_same_sound() {
    for (channels, bits, float) in [
        (1, 16, false),
        (2, 16, false),
        (1, 24, false),
        (2, 32, true),
        (1, 8, false),
    ] {
        let wav = tone(channels, bits, float);
        let ogg = wav_to_ogg(&wav).unwrap();
        assert_eq!(&ogg[..4], b"OggS");
        assert!(
            ogg.len() * (if bits >= 16 { 4 } else { 2 }) < wav.len(),
            "{channels}ch {bits}bit: {} → {}",
            wav.len(),
            ogg.len()
        );
        let (c, frames, peak) = decode(&ogg);
        assert_eq!(c, usize::from(channels));
        assert!((frames as i64 - 22_050).abs() < 64, "{frames} frames");
        assert!(
            (peak - 0.5).abs() < 0.05,
            "{channels}ch {bits}bit peak {peak}"
        );
    }
}

#[test]
fn not_a_wav_is_refused() {
    let err = wav_to_ogg(b"OggS not a wav").unwrap_err();
    assert!(err.starts_with("not a WAV file"), "{err}");
}

/// The Project tab's card reads a sound's length and rate from its
/// headers (the last Ogg page for an OGG), without decoding it.
#[test]
fn a_sound_length_is_read_from_its_headers() {
    let dir = std::env::temp_dir().join(format!("ember-editor-ogg-info-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = tone(2, 16, false);
    std::fs::write(dir.join("tone.wav"), &wav).unwrap();
    std::fs::write(dir.join("tone.ogg"), wav_to_ogg(&wav).unwrap()).unwrap();
    std::fs::write(dir.join("junk.ogg"), b"OggS nothing").unwrap();
    for name in ["tone.wav", "tone.ogg"] {
        let (secs, rate) = ember_editor::files::sound_info(&dir.join(name)).unwrap();
        assert!((secs - 0.5).abs() < 0.01, "{name}: {secs}");
        assert_eq!(rate, 44_100, "{name}");
    }
    assert_eq!(ember_editor::files::sound_info(&dir.join("junk.ogg")), None);
    assert_eq!(ember_editor::files::sound_info(&dir.join("none.wav")), None);
    let _ = std::fs::remove_dir_all(&dir);
}
