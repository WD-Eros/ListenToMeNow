//! RT safety (ADR-0001, I5): `Renderer::render` must never allocate or free.
//! The allocator below counts every allocation made inside `assert_no_alloc`
//! on this thread, so all rendering happens on the test thread.
//! assert_no_alloc only checks debug builds (its default `disable_release`).
#![cfg(debug_assertions)]

use assert_no_alloc::{assert_no_alloc, reset_violation_count, violation_count, AllocDisabler};
use rust_lib_listen_to_me_now::output::protocol::{stream_channel, EndReason, Marker, Transport};
use rust_lib_listen_to_me_now::output::quantize::{OutputSample, I24};
use rust_lib_listen_to_me_now::output::render::Renderer;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;

fn signal(frames: usize, channels: usize) -> Vec<f64> {
    (0..frames * channels)
        .map(|i| ((i % 997) as f64 / 997.0) - 0.5)
        .collect()
}

/// Drives every render path; only `render` runs with allocation disabled.
fn exercise<T: OutputSample + Default>() {
    let channels = 2;
    let (mut writer, reader) = stream_channel(RATE, channels);
    let shared = writer.shared().clone();
    let mut renderer = Renderer::<T>::new(reader, RATE);
    let mut out = vec![T::default(); 512 * channels];
    let audio = signal(4096, channels);
    let step = |renderer: &mut Renderer<T>, out: &mut Vec<T>| {
        assert_no_alloc(|| renderer.render(out));
    };

    reset_violation_count();
    let segment = |at, token, bits| Marker::Segment {
        at,
        token,
        source_bits: bits,
        resampling: false,
    };
    writer.push_marker(segment(0, 1, Some(24)));
    writer.push_frames(&audio);
    step(&mut renderer, &mut out); // steady, bit-perfect
    shared.set_gain(0.3);
    step(&mut renderer, &mut out); // gain ramp + dither
    writer.push_marker(segment(writer.write_pos(), 2, None));
    writer.push_frames(&audio);
    step(&mut renderer, &mut out); // lossy segment: dither at any gain
    shared.set_transport(Transport::Paused);
    step(&mut renderer, &mut out); // fade-out
    step(&mut renderer, &mut out); // paused silence
    shared.set_transport(Transport::Playing);
    step(&mut renderer, &mut out); // fade-in
    writer.request_flush();
    writer.push_marker(segment(writer.write_pos(), 3, Some(16)));
    writer.push_frames(&audio[..1024]);
    step(&mut renderer, &mut out); // flush + marker drop + refill
    for _ in 0..8 {
        step(&mut renderer, &mut out); // underrun
    }
    writer.push_frames(&audio[..1024]);
    writer.push_marker(Marker::End {
        at: writer.write_pos(),
        reason: EndReason::EndOfQueue,
    });
    step(&mut renderer, &mut out); // recovery + end
    step(&mut renderer, &mut out); // after end
    assert_eq!(violation_count(), 0, "render allocated or freed memory");
}

#[test]
fn render_never_allocates_for_any_output_format() {
    exercise::<i16>();
    exercise::<I24>();
    exercise::<i32>();
    exercise::<f32>();
}

#[test]
fn the_allocation_detector_works() {
    reset_violation_count();
    assert_no_alloc(|| drop(std::hint::black_box(vec![1u8; 16])));
    assert!(
        violation_count() > 0,
        "AllocDisabler did not count an allocation"
    );
    reset_violation_count();
}
