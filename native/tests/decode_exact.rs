//! Sample-exact decoding (ADR-0001, test strategy): decoded f64 * 2^(N-1)
//! must equal the source integers for every sample.

mod common;

use common::{
    first_frame_channel_assignment, noise, sine, stereo_chirp, temp_path, write_flac, write_wav,
    Signal,
};
use rust_lib_listen_to_me_now::decode::source::TrackSource;
use rust_lib_listen_to_me_now::error::EngineErrorKind;

fn decode_all(source: &mut TrackSource) -> Vec<f64> {
    let mut out = Vec::new();
    while source.read_into(&mut out).expect("decode") > 0 {}
    out
}

fn assert_exact(decoded: &[f64], signal: &Signal) {
    let expected = signal.expected_f64();
    assert_eq!(decoded.len(), expected.len(), "sample count");
    if let Some(i) = decoded.iter().zip(&expected).position(|(a, b)| a != b) {
        panic!(
            "sample {i}: decoded {} expected {}",
            decoded[i], expected[i]
        );
    }
}

fn check_file(signal: &Signal, path: &std::path::Path) {
    let mut source = TrackSource::open(path).expect("open");
    let format = source.format().clone();
    assert_eq!(format.sample_rate, signal.sample_rate);
    assert_eq!(format.channels, signal.channels);
    assert_eq!(format.bits_per_sample, Some(signal.bits));
    assert_eq!(format.total_frames, Some(signal.frames() as u64));
    assert_exact(&decode_all(&mut source), signal);
}

#[test]
fn flac_24_bit_96k_stereo_noise_is_exact() {
    let signal = noise(50_000, 2, 24, 96_000, 1);
    check_file(&signal, &write_flac(&signal, "noise24.flac"));
}

#[test]
fn flac_16_bit_44k_stereo_noise_is_exact() {
    let signal = noise(40_000, 2, 16, 44_100, 2);
    check_file(&signal, &write_flac(&signal, "noise16.flac"));
}

#[test]
fn flac_24_bit_mono_sine_is_exact() {
    let signal = sine(30_000, 1, 24, 48_000, 997.0);
    check_file(&signal, &write_flac(&signal, "sine24-mono.flac"));
}

#[test]
fn wav_16_bit_is_exact() {
    let signal = noise(20_000, 2, 16, 44_100, 3);
    check_file(&signal, &write_wav(&signal, "noise16.wav"));
}

#[test]
fn wav_24_bit_is_exact() {
    let signal = noise(20_000, 2, 24, 96_000, 4);
    check_file(&signal, &write_wav(&signal, "noise24.wav"));
}

#[test]
fn wav_32_bit_is_exact() {
    // Only 32-bit values can tell a true f64 path from an f32 shortcut.
    let signal = noise(20_000, 2, 32, 192_000, 8);
    check_file(&signal, &write_wav(&signal, "noise32.wav"));
}

#[test]
fn wav_8_bit_is_exact() {
    let signal = noise(5_000, 1, 8, 22_050, 9);
    check_file(&signal, &write_wav(&signal, "noise8.wav"));
}

#[test]
fn flac_lpc_stereo_decorrelated_is_exact_in_16_and_24_bit() {
    for bits in [16, 24] {
        let signal = stereo_chirp(50_000, bits, 48_000);
        let path = write_flac(&signal, &format!("chirp{bits}.flac"));
        let assignment = first_frame_channel_assignment(&std::fs::read(&path).unwrap());
        assert!(
            (8..=10).contains(&assignment),
            "fixture must use stereo decorrelation, got {assignment}"
        );
        check_file(&signal, &path);
    }
}

#[test]
fn flac_six_channels_is_exact() {
    let signal = noise(10_000, 6, 16, 48_000, 10);
    check_file(&signal, &write_flac(&signal, "noise-6ch.flac"));
}

#[test]
fn codec_names_are_reported() {
    let signal = noise(1_000, 2, 16, 44_100, 11);
    let flac = TrackSource::open(&write_flac(&signal, "codec.flac")).unwrap();
    assert_eq!(flac.format().codec, "flac");
    let wav = TrackSource::open(&write_wav(&signal, "codec.wav")).unwrap();
    assert!(
        wav.format().codec.starts_with("pcm"),
        "{}",
        wav.format().codec
    );
}

#[test]
fn read_into_returns_the_number_of_frames_appended() {
    let signal = noise(20_000, 2, 16, 44_100, 12);
    let mut source = TrackSource::open(&write_flac(&signal, "count.flac")).unwrap();
    source.seek_to_frame(4097).unwrap();
    let mut out = vec![0.0; 3]; // existing content must be kept
    let n = source.read_into(&mut out).unwrap();
    assert_eq!(n, 4095, "rest of the 4096-frame block");
    assert_eq!(out.len(), 3 + n * 2);
}

fn check_seeks(signal: &Signal, path: &std::path::Path, targets: &[u64]) {
    let expected = signal.expected_f64();
    let ch = usize::from(signal.channels);
    let mut source = TrackSource::open(path).expect("open");
    let mut scratch = Vec::new();
    source.read_into(&mut scratch).unwrap(); // mid-stream, not at EOF
    for &frame in targets {
        source.seek_to_frame(frame).expect("seek");
        let decoded = decode_all(&mut source);
        assert!(
            decoded == expected[frame as usize * ch..],
            "{path:?}: seek to {frame}"
        );
    }
}

#[test]
fn seek_backward_forward_and_to_block_starts() {
    let targets = [4096, 8192, 4095, 40_000, 3, 59_999, 12_288, 0];
    let flac = noise(60_000, 2, 24, 96_000, 13);
    check_seeks(&flac, &write_flac(&flac, "seek-any.flac"), &targets);
    let chirp = stereo_chirp(60_000, 16, 48_000);
    check_seeks(&chirp, &write_flac(&chirp, "seek-lpc.flac"), &targets);
    let wav = noise(60_000, 2, 16, 44_100, 14);
    check_seeks(&wav, &write_wav(&wav, "seek-any.wav"), &targets);
}

#[test]
fn seek_past_the_end_then_back_resumes_decoding() {
    let signal = noise(10_000, 2, 16, 44_100, 15);
    let path = write_flac(&signal, "seek-back.flac");
    let mut source = TrackSource::open(&path).unwrap();
    for beyond in [10_001, u64::MAX] {
        source.seek_to_frame(beyond).unwrap();
        assert!(decode_all(&mut source).is_empty());
        source.seek_to_frame(5_000).unwrap();
        assert!(decode_all(&mut source) == signal.expected_f64()[10_000..]);
    }
}

#[test]
fn empty_file_is_reported_as_unsupported_format() {
    let path = temp_path("empty.flac");
    std::fs::write(&path, []).unwrap();
    assert_eq!(
        TrackSource::open(&path).unwrap_err().kind,
        EngineErrorKind::UnsupportedFormat
    );
}

#[test]
fn accurate_seek_returns_exactly_the_remaining_samples() {
    let signal = noise(60_000, 2, 24, 96_000, 5);
    let path = write_flac(&signal, "seek.flac");
    let expected = signal.expected_f64();
    let mut source = TrackSource::open(&path).expect("open");
    // Frames that are not block-aligned, plus the edges.
    for frame in [0u64, 1, 4095, 4097, 33_333, 59_999] {
        source.seek_to_frame(frame).expect("seek");
        let decoded = decode_all(&mut source);
        let start = frame as usize * 2;
        assert_eq!(
            decoded.len(),
            expected.len() - start,
            "length after seek to {frame}"
        );
        assert!(
            decoded == expected[start..],
            "samples after seek to {frame}"
        );
    }
}

#[test]
fn seek_past_the_end_yields_no_samples() {
    let signal = noise(10_000, 2, 16, 44_100, 6);
    let mut source = TrackSource::open(&write_flac(&signal, "seek-end.flac")).expect("open");
    source.seek_to_frame(10_000).expect("seek to end");
    assert!(decode_all(&mut source).is_empty());
}

#[test]
fn missing_file_is_reported_as_file_not_found() {
    let err = TrackSource::open(&temp_path("does-not-exist.flac")).unwrap_err();
    assert_eq!(err.kind, EngineErrorKind::FileNotFound);
}

#[test]
fn garbage_file_is_reported_as_unsupported_format() {
    let path = temp_path("garbage.flac");
    std::fs::write(&path, vec![0x5Au8; 4096]).expect("write");
    let err = TrackSource::open(&path).unwrap_err();
    assert_eq!(err.kind, EngineErrorKind::UnsupportedFormat);
}

#[test]
fn track_source_can_move_to_the_decoder_thread() {
    fn assert_send<T: Send + 'static>() {}
    assert_send::<TrackSource>();
}

#[test]
fn float_wav_has_no_integer_depth() {
    // 32-bit float PCM must not pass as 32-bit integer: it is dithered on
    // integer outputs and may exceed full scale.
    let path = common::temp_path("float.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 44_100,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..2_000 {
        writer.write_sample((i as f32 / 2_000.0) - 0.5).unwrap();
    }
    writer.finalize().unwrap();
    let source = TrackSource::open(&path).unwrap();
    assert_eq!(source.format().bits_per_sample, None);
}
