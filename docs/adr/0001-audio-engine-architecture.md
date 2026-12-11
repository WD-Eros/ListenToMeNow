# ADR-0001: Audio engine architecture (Phase 1)

- **Status:** Accepted (2026-12-05). Owner decisions: Q1 → minSdk 26 (Android 8.0+); Q2 → shared output by default, "Direct output (exclusive)" offered in Sound Engineer mode.
- **Date:** 2026-12-05
- **Scope:** `native/` engine (decode, output, transport, gapless, engine-side queue) plus the minimal Flutter test screen.
- **Reversibility:** everything below is a two-way door behind module boundaries. The exception is the Android minimum version, which is a product decision (Q1).

> **Résumé (FR).** Trois threads : contrôle (état, file d'attente), décodage (fichiers, symphonia, rubato) et callback audio temps réel (aucune allocation, aucun verrou). Le son reste en f64 jusqu'au dernier moment ; à volume 100 % la sortie est identique au fichier (bit-perfect). Sous Linux, le vrai bit-perfect passe par l'accès direct à la carte (`hw:`), car PipeWire rééchantillonne tout en 48 kHz sur ta machine. **Décision à prendre :** cpal impose Android 8.0 minimum (question Q1).

## Context

Phase 1 is done when a 24-bit/96 kHz FLAC plays without crackles, without resampling if the card supports that rate, and album transitions are gapless. The binding constraints are product rule 1 (nothing heavy at startup) and rule 2 (bit-perfect, f64 internally, rubato only when the output imposes it, dithered software volume), plus the real-time callback rule (no allocation, no blocking lock, no I/O).

Facts checked on 2026-12-05, from crate sources and the dev machine (not from memory):
- **Dev PC.** The ALC256 analog output (`hw:CARD=PCH,DEV=0`, currently closed) supports 44.1/48/96/192 kHz at up to 24 bits. The USB headset H340 is 44.1 kHz S16_LE only, and PipeWire holds it open as the default sink. PipeWire runs `clock.allowed-rates = [ 48000 ]`, so everything routed through PipeWire is resampled.
- **FRB 2.13.** Enums with fields become `@freezed sealed class`. Codegen requires `freezed_annotation`, `freezed`, and `build_runner` to be declared, then runs build_runner itself. `u64`/`usize` map to Dart `BigInt`.
- **Android.** Flutter 3.50's default `minSdk` is 24, the `rust_builder` plugin declares `minSdkVersion 19`, and NDK 28.2 ships `libaaudio.so` stubs only from API 26.

## Decision

### D1. Threading: control actor, decoder thread, RT callback

```
Dart -FRB async fn-> api::player -mpsc<ControlMsg>-> [ltmn-control] -StreamSink<EngineEvent>-> Dart
                                                       | mpsc<DecoderCmd>        ^ ControlMsg::Decoder(evt)
                                                       v                         |
                                                  [ltmn-decoder] --rtrb<f64> samples + rtrb<Marker>--> [cpal callback]
                                                       `-- flush_to (atomic) -------------------------------> |
                               [ltmn-control] -- transport, gain (atomics) ---------------------------------> |
                               [ltmn-control] <-- playhead, acks, xruns, clips, device_error (atomics) ------'
```
- **Control thread (actor).** The only owner of engine state: the queue, the state machine, the cpal `Stream` (Send + Sync in cpal 0.18), and the event sink. Its single inbox is a `std::sync::mpsc` channel that carries both API commands and decoder events. A `recv_timeout(50 ms)` tick polls the callback's atomics and emits events. It never does file I/O.
- **Decoder thread.** Owns the symphonia readers/decoders (current track plus the pre-opened next one), the resampler, and both ring producers. All file I/O happens here. When the ring is full it waits with `recv_timeout(20 ms)` on its own command channel, so seek and stop wake it immediately.
- **RT callback (`Renderer<T>::render`).** Reads the rings, applies ramps, gain, and dither, writes the device buffer, and publishes atomics. It does no allocation, takes no lock, makes no syscall, logs nothing, and never clones or drops an `Arc`. Errors are recorded as counters or codes.
- **Laziness.** `init_app` is unchanged. The engine singleton (`OnceLock`) and the control thread start on the first API call; the decoder thread on the first `set_queue`; the device on the first `play`. Device enumeration only runs inside `list_output_devices`.

### D2. Crates (versions checked with `cargo search` on 2026-12-05)

| Crate | Version | Use |
|---|---|---|
| symphonia | 0.6.1 | default features plus `mp3`, `aac`, `alac`, `isomp4`, `aiff` |
| cpal | 0.18.2 | default features (ALSA host only on Linux); a non-Android target dependency until step 9 |
| rubato | 5.1.0 | default (`fft_resampler`); `Fft<f64>` |
| rtrb | 0.4.1 | SPSC sample ring and marker ring |
| thiserror / log | 2.0.21 / 0.4.35 | errors and logging. FRB's `setup_default_user_utils` routes `log` to logcat and oslog only; on Linux/Windows the engine installs a minimal stderr logger on first use. Release builds cap the level at `Warn` |
| jni / ndk-context (Android only) | 0.22.4 / 0.1.1 | context bootstrap for cpal (the same versions cpal uses) |
| dev: flacenc / hound / assert_no_alloc | 0.5.1 / 3.5.1 / 1.1.2 | FLAC (up to 24-bit) and WAV synthesis; RT allocation check (`warn_debug`) |

Add `[profile.dev.package."*"] opt-level = 3` so debug app builds still decode and resample in real time. Crackle checks are always done on `--profile` builds. All the crates above are GPL-3.0-compatible (MPL-2.0, Apache-2.0, MIT, BSD).

**symphonia 0.6 facts.**
- Gapless is `AudioDecoderOptions::gapless` (default `true`), not a cargo feature. It trims encoder delay and padding for MP3 (LAME/Xing) and Vorbis/Ogg.
- FLAC, WAV, AIFF, and ALAC need no trimming. AAC in MP4 is **not** trimmed in 0.6.1.
- FLAC decodes to `i32`, MSB-aligned; the real bit depth is in `codec_params().bits_per_sample`.
- End of stream is `next_packet() == Ok(None)`.
- There is no Opus decoder.

**cpal 0.18 limitations and what we do about them.**

| Limitation | Phase 1 | Later |
|---|---|---|
| Shared endpoints accept any rate and resample silently (PipeWire's ALSA plugin; AAudio falls back to a hard-coded 15-rate list when the device reports none) | Classify devices as Direct or Shared; only Direct can claim bit-perfect; Android uses the MixerRate policy (D4) | cpal `pipewire` host; Android 14 bit-perfect USB |
| WASAPI is shared mode only (with the Windows resampler) | n/a | Our own WASAPI-exclusive backend behind `OutputBackend` (Phase 6) |
| ALSA `I24` is 4-byte `S24_LE` only; packed `S24_3LE` is unsupported | Choose I32 or I16 instead | Upstream patch if a DAC needs it |
| Opening `hw:` fails with `DeviceBusy` while PipeWire holds the card (no ReserveDevice1) | Error event, then fall back to the default device | ReserveDevice1 over D-Bus |
| Android is AAudio, hard-linked (API 26+), and needs `ndk_context` (JavaVM + Context), which Flutter never initializes | JNI bootstrap (D9, step 9) | An OpenSL ES/oboe backend, if Android 7 stays a target |
| No RT thread priority without `realtime-dbus` | `BufferSize::Default`, a 2 s ring, and an xrun counter | Enable it if xruns are measured |

### D3. Sample path and bit-perfect rules
1. Decoder output goes through `copy_to_slice_interleaved::<f64>`. symphonia divides by 2^(W-1), where W is the container width. This is exact for every integer sample, because 32 bits fit in the f64 mantissa.
2. The decoder thread works in f64: channel mapping (identity, or mono duplicated to stereo), then optional resampling. The ring carries interleaved f64 at the output rate.
3. The callback computes `y = x * g` (skipped when `g == 1.0`) and then quantizes:
   - **F32:** `y as f32`. Exact for sources up to 24 bits at unity. Never dithered.
   - **I16/I24/I32 (Q bits):** `v = round(y * 2^(Q-1) + d)`, clamped to `[-2^(Q-1), 2^(Q-1)-1]`. At unity with source depth N <= Q, `y * 2^(Q-1) = s * 2^(Q-N)` is an exact integer, so the output bits are the source bits, left-aligned.
   - **Dither `d`:** TPDF, the sum of two independent uniforms in [-0.5, 0.5) LSB, from a per-channel xorshift64* generator, with no noise shaping. It is applied **iff** the output is an integer format **and** at least one of these holds: `g != 1.0`, resampling is active, the source is lossy (no integer bit depth: MP3, AAC, Vorbis), N > Q, or a ramp is running. Otherwise `d = 0`. Per-channel generators are seeded through splitmix64 so small seeds stay uncorrelated.
   - Clipped samples (from resampler overshoot) are counted. Clipping is judged on `y * 2^(Q-1)` before dither, so dither alone never counts as a clip.
4. **Format choice.** Direct: the deepest integer format (I32 > I24 > I16); F32 only if that integer format is shallower than the source. Shared: F32 (mixer-native), else the deepest integer format.
5. **Reported `bit_perfect`** = Direct, and no resampling, and identity channel map, and `g == 1.0`, and no dither. Shared paths never claim it.
6. **Volume** is a linear gain in [0, 1]; 100 % in the UI is exactly `1.0`. Gain changes ramp over one callback.

### D4. Rate negotiation and stream re-open
`negotiate(caps, source, class) -> OutputPlan` is a pure function over our own `DeviceCaps` type, independent of cpal.
- **Device class.** Direct = ALSA `hw:` PCMs (later also WASAPI exclusive). Shared = everything else.
- **SourceRate policy (Linux, both classes).** Open at the source rate Rs if a config supports (channels, Rs). Otherwise pick the smallest supported rate above Rs, or failing that the highest supported rate, and resample. On a Shared Linux device PipeWire may still resample; we report Shared, and users who configure `allowed-rates` get native rates.
- **MixerRate policy (Android).** Open at `AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE` (read via JNI; fall back to 48 kHz), and resample in the engine whenever Rs differs, so the OS resampler never runs.
- **Resampler.** rubato `Fft<f64>` built with `Fft::new_custom(rs, ro, 4096, 1, ch, WindowFunction::BlackmanHarris2, FixedSync::Input)`. One large FFT block puts the cutoff closest to Nyquist, and the extra latency doesn't matter behind a 2 s ring. Trim `output_delay()` frames at stream start. At stream end, feed the partial chunk (`Indexing::partial_len`) and then zeros until exactly `round(n_in * Ro / Rs)` frames have come out since the last reset. `Async` sinc and poly resamplers are not used.
- **Re-open.** If the next track's plan differs from the open stream (different rate under SourceRate, or different channel count), the decoder pushes `Marker::End(Reconfigure)`. Control waits for the callback's `drained` ack, drops the stream, opens a new one, and hands fresh rings to the decoder.
- **Gapless is guaranteed only between tracks with the same sample rate and channel count.** Under MixerRate, only the channel count must match. Bit-perfect wins over gapless by design: a mismatch costs one device open (tens of ms).
- **Buffers.** `BufferSize::Default`. The sample ring holds 2 s at the output rate Ro (about 3 MB at 96 kHz stereo); the marker ring holds 64 entries. Call `stream.play()` once 200 ms are buffered, or at end of data.

### D5. Gapless
- **Pre-open.** When track k starts decoding, control sends `SetNext(k+1)`. The decoder probes it and builds its decoder right away, so broken files surface early and are skipped.
- **Handoff inside the decoder loop.** When track k returns `Ok(None)` and the plans are compatible, the decoder starts decoding k+1 into the same ring in the same loop iteration, and pushes `Marker::Segment` at the exact boundary frame. The ring never drains: it holds at least 200 ms (normally 2 s), and the handoff costs one packet decode.
- **Resampled streams.** Same Rs: the same rubato instance continues without a flush, so the output is bit-identical to the same wrapper fed the unsplit signal. Different Rs (only possible under MixerRate): exact flush of the old instance, then a new instance.
- **Exact boundary.** The callback applies each marker at its frame. `TrackChanged` and `Position` follow the marker, not the decoder.

### D6. Seek, pause, position
- **Seek.** The decoder:
  1. stores `flush_to = write_pos` (Release);
  2. calls `seek(SeekMode::Accurate, ..)` and then `decoder.reset()`;
  3. drops `required_ts - actual_ts` frames, which makes the seek sample-accurate;
  4. resets the resampler;
  5. pushes `Marker::Segment` at `write_pos` and refills.

  The callback then ramps down over 5 ms of old audio (skipped if the output is already silent, for example while paused), discards up to `flush_to`, drops markers with `at < flush_to`, and ramps up over 5 ms of new audio.
- **Pause.** Control sets `transport = Paused`. The callback ramps down over 5 ms, then writes zeros **without consuming the ring**, and acks. Control then calls `stream.pause()`; if the backend returns `UnsupportedOperation`, the zeros simply continue. Resume is `stream.play()` plus `transport = Playing`, which ramps up over 5 ms from the same frame. Ramps only happen on user transport actions, never during playback or at gapless boundaries.
- **Underrun.** Render what is available with a ramp-down, fill the rest with zeros, count the event, and ramp up when data returns. Refills after a flush, and the silence after `End`, are not counted as underruns.
- **Position.** After each callback, publish one `AtomicU64 playhead` packed as (segment token: 16 bits | frames since segment start: 48 bits). Control maps each token to (queue index, offset frames) from the decoder's `SegmentQueued` events. `Position` is emitted at 10 Hz while playing, and immediately after a seek or a track change. Accuracy is one device period. The callback also publishes cpal's latency (`playback - callback`) so it can be compensated in Phase 3 (lyrics).

### D7. Module layout (`native/src/`, 200-400 lines per file)
| File | Responsibility |
|---|---|
| `lib.rs` | Module declarations |
| `error.rs` | `EngineError` / `EngineErrorKind` (thiserror); mapping from symphonia and cpal errors |
| `api/engine.rs` | Existing `engine_version` and `init_app` (stays trivial) |
| `api/player.rs` | FRB commands and event stream: validate, then forward to the engine |
| `api/types.rs` | FRB DTOs only (events, infos, error kinds) |
| `engine/mod.rs` | `EngineHandle` lazy singleton, `Command`, thread spawning |
| `engine/control.rs` | Control actor: state machine, device lifecycle, atomics polling, events |
| `engine/queue.rs` | Engine-side queue (items with tokens, current item, next/previous); pure |
| `engine/events.rs` | `EventSink` trait: FRB `StreamSink` adapter (replaced on re-subscribe) and a test collector |
| `decode/mod.rs` | Decoder thread loop: commands, pre-open, gapless handoff, ring push, markers |
| `decode/source.rs` | `TrackSource`: probe/open, `SourceFormat`, accurate seek, packet to f64 |
| `decode/convert.rs` | `GenericAudioBufferRef` to interleaved f64; channel mapping |
| `decode/resample.rs` | rubato wrapper: delay trim, exact-length flush, continuity across tracks |
| `output/mod.rs` | `OutputBackend` trait, `OutputPlan`, `DeviceCaps`, `DeviceClass`, `RatePolicy` |
| `output/protocol.rs` | `SharedState` atomics, `Marker`, playhead packing, ring sizing |
| `output/render.rs` | `Renderer<T>::render` (the RT code) |
| `output/quantize.rs` | `OutputSample` for `i16`, `I24`, `i32`, `f32`; TPDF dither; PRNG |
| `output/negotiate.rs` | Pure plan selection (D3.4, D4) |
| `output/cpal_backend.rs` | Device enumeration (default plus `hw:`), typed stream per plan, error callback to atomics |
| `output/null_backend.rs` | Device-less backend: manual pull (tests) or a paced thread (CI and the debug-only `"null"` device) |
| `platform/android.rs` | `cfg(android)`: JNI `nativeInit(context, mixerRate)` calls `ndk_context::initialize_android_context` and stores the mixer rate; `nativeBecomingNoisy()` pauses |

Other locations:
- Rust tests: `native/tests/{common/mod.rs, decode_exact.rs, gapless.rs, render_rt_safety.rs, engine_flow.rs}`, plus `native/tests/fixtures/` with `generate.sh`.
- Dev CLI: `native/examples/play.rs`.
- Flutter: the test screen in `app/lib/features/player/`, and `app/integration_test/player_test.dart`.

### D8. Public FRB API (`native/src/api/`)
```rust
// player.rs: async in Dart. Commands enqueue and return; outcomes arrive as events.
pub fn engine_events(sink: StreamSink<EngineEvent>) -> Result<(), EngineError>; // latest subscriber wins
pub fn set_queue(paths: Vec<String>, start_index: u32, autoplay: bool) -> Result<(), EngineError>;
pub fn play() -> Result<(), EngineError>;
pub fn pause() -> Result<(), EngineError>;
pub fn stop() -> Result<(), EngineError>;
pub fn seek(position_ms: u32) -> Result<(), EngineError>;
pub fn skip_next() -> Result<(), EngineError>;
pub fn skip_previous() -> Result<(), EngineError>;
pub fn set_volume(gain: f64) -> Result<(), EngineError>;
pub fn list_output_devices() -> Result<Vec<OutputDeviceInfo>, EngineError>; // slow: never at startup
pub fn set_output_device(device_id: Option<String>) -> Result<(), EngineError>; // None = system default

// types.rs
pub enum EngineEvent {                                   // Dart: sealed class (freezed, via FRB)
    StateChanged { state: PlaybackState },
    TrackChanged { queue_index: u32, track: TrackInfo }, // first frame of the track was rendered
    Position { queue_index: u32, position_ms: u32 },
    OutputChanged { output: OutputInfo },                // on (re)open and when dithering/bit_perfect flips
    QueueEnded,
    Error { kind: EngineErrorKind, message: String, queue_index: Option<u32> },
}
pub enum PlaybackState { Idle, Buffering, Playing, Paused, Stopped }
pub struct TrackInfo { pub path: String, pub codec: String, pub sample_rate: u32,
    pub bits_per_sample: Option<u8>, pub channels: u8, pub duration_ms: Option<u32> }
pub struct OutputInfo { pub device_name: String, pub path: OutputPath, pub sample_rate: u32,
    pub sample_format: OutputSampleFormat, pub resampling: bool, pub dithering: bool, pub bit_perfect: bool }
pub enum OutputPath { Direct, Shared }
pub enum OutputSampleFormat { I16, I24, I32, F32 }
pub struct OutputDeviceInfo { pub id: String, pub name: String, pub path: OutputPath, pub is_default: bool }
pub enum EngineErrorKind { InvalidArgument, FileNotFound, AccessDenied, UnsupportedFormat, DecodeFailed,
    UnsupportedChannelLayout, DeviceUnavailable, DeviceBusy, EngineUnavailable, Internal }
pub struct EngineError { pub kind: EngineErrorKind, pub message: String } // thrown as a Dart exception
```
- Times are `u32` milliseconds, because FRB maps `u64` to `BigInt`.
- `message` is English diagnostics only. The UI shows ARB text keyed by `kind`, so nothing is hard-coded.
- Re-subscribing (for example after a hot restart) immediately replays the current state, output, track, and position.

### D9. Android bootstrap (step 9)
- **Context bootstrap.** Kotlin `AudioBootstrap` loads the Rust library (`System.loadLibrary`) and calls `nativeInit(applicationContext, mixerRate)` from `MainApplication.onCreate`, so every entry point of the process (the activity now, a playback service later) is covered. The mixer rate is `AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE`, read in Kotlin. The Rust side exports `Java_org_listentomenow_listen_1to_1me_1now_AudioBootstrap_nativeInit` (JNI escapes `_` as `_1`). It stores the JavaVM plus a global ref, and costs microseconds.
- **minSdk 26** for both the app and `rust_builder`, if Q1 is answered (a).
- **No cpal `realtime` feature.** It forces AAudio LowLatency mode, which costs power and brings nothing for music.
- **File access.** No permission in Phase 1: `file_selector_android` copies each picked file into the app cache and returns its path. READ_MEDIA_AUDIO arrives with the library scan (Phase 2).

## Test strategy
- **Deterministic fixtures.**
  - Lossless fixtures are synthesized inside the tests: seeded noise, a sine, and a chirp; 16- and 24-bit; 44.1 and 96 kHz. They are encoded with flacenc (FLAC) or hound (WAV).
  - Lossy gapless pairs (MP3 via libmp3lame, Vorbis via libvorbis; a few seconds each, split from one known signal) are committed together with `native/tests/fixtures/generate.sh` (ffmpeg 6.1 on the dev machine).
  - CI needs neither ffmpeg nor a sound card.
- **Sample-exact decoding.** For FLAC and WAV at 16 and 24 bits, the decoded f64 times 2^(N-1) equals the source integers for every sample. Accurate seeks to random frames return exactly `source[k..]`.
- **Bit-perfect rendering.** Exhaustive quantizer tests over all 2^16 and 2^24 input values for I16, I24, I32, and F32 at unity, all exact. End to end, FLAC through the engine to `I32` must equal `source << 8`. Dither must be active exactly when the D3 rule says so, and the total error must stay within ±1.5 LSB.
- **Gapless.**
  - One continuous 24-bit signal is split into two FLACs at a frame that is not a multiple of the block size. The engine output (null backend, manual pull) must equal the original, sample for sample and at the same length.
  - Through 44.1 -> 48 kHz resampling, the output must be bit-identical to the resample wrapper fed the unsplit signal.
  - For the MP3/Vorbis pairs, the total length must equal the original exactly (proof that trimming works), with no boundary step larger than the signal's own largest step.
- **RT safety.** `render_rt_safety.rs` installs `assert_no_alloc::AllocDisabler` as the global allocator. It drives `render()` on the test thread through every path (steady, gain change, dither, flush, markers, pause/resume, underrun, end) inside `assert_no_alloc`, and asserts `violation_count() == 0`. The counter is thread-local, which is why the render must run on the test thread.
- **Negotiation.** Table tests with fake caps: ALC256-like, H340-like (44.1 kHz/16-bit only), PipeWire-like (accepts anything), and AAudio-like (I16/F32, mixer rate 48 kHz).
- **Engine flow.** Control plus decoder plus null backend (paced thread), checking the event order: `set_queue`, `play`, `TrackChanged`, increasing `Position`, seek, pause/resume, `QueueEnded`.
- **Flutter integration (CI, Linux, xvfb).** Uses the debug-only `"null"` device (cargokit maps Flutter debug builds to Cargo debug) to play a WAV written to a temp directory, and asserts the event sequence through FRB.
- **CI.** Add `libasound2-dev` to the `rust` job (cpal needs alsa-sys).
- **Manual acceptance (owner).**
  - (1) Dev PC, device `hw:CARD=PCH,DEV=0`, 24/96 FLAC, `--profile` build: `cat /proc/asound/card0/pcm0p/sub0/hw_params` shows `format: S32_LE` and `rate: 96000 (96000/1)`, and the xrun counter stays at 0 over a full album.
  - (2) H340 through PipeWire: it plays, and is reported Shared, not bit-perfect.
  - (3) Redmi: 44.1 and 96 kHz files are resampled by rubato to the mixer rate, with no crackles and gapless album transitions.

## Alternatives considered
- **Threading.**
  - Decoding inside the callback (pull model): puts I/O and allocation on the RT thread.
  - A Mutex-shared state mutated by API threads: races between API calls, the decoder, and ticks.
  - A tokio runtime: no benefit over two plain threads, and it blurs the RT boundary.
- **Rings.**
  - `ringbuf` 0.6: equivalent; rtrb's chunk API (O(1) skip on flush) and narrow RT scope are preferred.
  - Channels into the callback: they allocate on send.
- **Ring payload.**
  - Device-format samples: volume, pause, and seek would lag by the 2 s ring.
  - f32: breaks the f64 rule to save about 1.5 MB.
- **Position.** Events sent from the callback through a channel: allocations and syscalls on the RT thread.
- **Resampler.**
  - `Async::new_sinc`: a variable ratio isn't needed and it costs more CPU.
  - `Async::new_poly`: no anti-aliasing (breaks rule 2).
  - Letting Android resample: quality varies by OS version.
- **Output backend.**
  - cpal `pipewire` host: adds libpipewire-dev and clang build dependencies, and still resamples at `allowed-rates`.
  - cpal `pulseaudio` host: the same problems, plus more resampling.
  - cpal 0.15 (oboe-based, works on Android 7): loses I24, the unified errors, and the ALSA fixes.
  - The `oboe` crate now: a second backend plus a C++ build, before the owner has decided Q1.
- **API.**
  - An opaque `AudioEngine` handle: brittle across hot restarts, and more plumbing.
  - A flat event struct (no freezed): loses exhaustive matching.
  - `u64` fields: become `BigInt` in Dart.
- **Fixtures.**
  - Committing every binary: opaque and large.
  - Running ffmpeg at test time: adds a CI dependency.

## Consequences
- **Positive.**
  - Bit-perfect and gapless playback are proven by sample-exact tests.
  - RT safety is enforced by tests.
  - Startup is untouched, since everything is lazy.
  - Backends (null, cpal, a future WASAPI-exclusive, OpenSL ES) swap behind `OutputBackend`.
- **Negative.**
  - Three threads and a lock-free protocol mean more moving parts than a mutex design.
  - The ring costs about 3 MB.
  - FRB plus freezed adds a build_runner step (and three Dart dev dependencies).
  - Linux bit-perfect needs a Direct device, which takes that card exclusively.
  - AAC is not gapless in Phase 1.
- **Risks.** See below.

## Contracts
**RT protocol (`output/protocol.rs`).**
```rust
pub enum Marker {   // Copy; pushed only by the decoder, with non-decreasing `at`
    Segment { at: u64, token: u16, source_bits: Option<u8>, resampling: bool }, // dither per D3.3
    End { at: u64, reason: EndReason },                // EndReason::{EndOfQueue, Reconfigure}
}
// SharedState (Arc, one per stream). Decoder -> callback: flush_to: AtomicU64.
// Control -> callback (last writer wins): transport: AtomicU8, gain_bits: AtomicU64.
// Callback -> control: playhead: AtomicU64, read_pos: AtomicU64, transport_ack: AtomicU8,
//   stream_end: AtomicU8, xruns / clipped / device_error / latency_frames: AtomicU32.
```
- **I1.** There is exactly one producer (the decoder) for samples, markers, and `flush_to`, and exactly one consumer (the callback).
- **I2.** Positions are frames counted since the stream was created. `write_pos`, `read_pos`, and `flush_to` never decrease.
- **I3.** A marker takes effect before frame `at` is rendered. Every track start and every seek has a `Segment` at its first frame.
- **I4.** Once the callback sees `flush_to > read_pos`, no frame below `flush_to` is rendered after the 5 ms ramp-down, and markers with `at < flush_to` are dropped.
- **I5.** `render` never blocks, allocates, or frees. Missing data renders as zeros.
- **I6.** With `g == 1.0`, no ramp, and `requantize == false`, the output is exactly the left-aligned source samples.

**API boundary (validated before enqueueing; `Ok` means accepted, not completed):**
- `paths`: 1 to 10 000 items. Each must be non-empty, absolute, at most 4096 bytes, and contain no NUL. File existence is checked by the decoder (reported as `Error { FileNotFound }`), never on the calling thread.
- `start_index` must be less than `paths.len()`.
- `gain` must be finite and within [0.0, 1.0] (no boost in Phase 1).
- `position_ms`: the decoder clamps it to the duration; seeking past the end skips to the next track.
- `device_id`: `None`, an id returned by the last `list_output_devices`, or an ALSA PCM name such as `hw:0,0`. The id `"null"` is accepted only with `debug_assertions`.

## Implementation steps
Each step must pass `cargo fmt`/`clippy`/`test` and `flutter analyze`, and the app must still launch on Linux and Android. Each crate is added in the step that first uses it.
1. **Foundations.** `[profile.dev.package."*"]`, `error.rs`, and `output/quantize.rs` with exhaustive exactness and dither tests.
2. **Decoding.** `decode/source.rs`, `decode/convert.rs`, `tests/common`, and `tests/decode_exact.rs` (FLAC/WAV exactness, accurate seek).
3. **RT core.** `output/protocol.rs`, `output/render.rs`, `output/null_backend.rs` (manual pull), render unit tests (markers, flush, ramps, underrun), and `tests/render_rt_safety.rs`.
4. **Decoder thread and gapless.** `decode/mod.rs` (pre-open, handoff, `End`, reconfigure signal), `output/negotiate.rs` with table tests, and `tests/gapless.rs` with the FLAC splits and the MP3/Vorbis fixtures plus `generate.sh`.
5. **First sound on Linux.** cpal as a non-Android target dependency, `output/cpal_backend.rs`, `libasound2-dev` in CI, and the dev CLI `examples/play.rs` (`cargo run --release --example play -- --device hw:CARD=PCH,DEV=0 a.flac b.flac`). Check: `hw_params` shows 96000 Hz and S32_LE, and the transition is gapless by ear.
6. **Resampling.** `decode/resample.rs`. Tests cover exact length, delay alignment, a recorded SNR floor, and bit-identical gapless output through the resampler. Check with the CLI on the H340 (44.1 kHz only).
7. **Engine actor.** `engine/{mod,control,queue,events}.rs` and `tests/engine_flow.rs` (event order, seek, pause, skip, queue end, device-error path).
8. **FRB API and test screen.** `api/{player,types}.rs`; add `freezed_annotation` plus the dev dependencies `freezed` and `build_runner`; run codegen. Build `app/lib/features/player/` (path picker, transport, volume, output info with the bit-perfect flag, ARB strings in fr and en), and `integration_test/player_test.dart` on the `"null"` device. Re-measure startup; it must not move.
9. **Android (after Q1).** minSdk 26, cpal for Android, `platform/android.rs` plus Kotlin `AudioBootstrap`, MixerRate, READ_MEDIA_AUDIO. Verify on the Redmi with a `--profile` build, and record the startup time.
10. **Acceptance.** Run the manual acceptance list, record the figures in `docs/ROADMAP.md`, and set this ADR to Accepted, noting any deviations.

## Implementation notes (steps 1-3, 2026-12-06)
Deviations and findings from implementation and adversarial review:
- **Seek alignment.** The position after a seek comes from the first decoded packet's `pts + trim_start`, never from `SeekedTo` (Vorbis lands 1024 frames off, MKV lands after the target). If the container lands late, the seek backs off and retries; after end of stream the file is reopened first (MP4/MKV readers cannot seek from EOF).
- **Lossy preroll.** Lossy seeks start 8192 frames early and discard them, so MP3/Vorbis output is bit-identical to a continuous decode. AAC is not: symphonia's AAC decoder keeps random state (noise substitution), so a seek is position-exact but not bit-identical.
- **MKV timestamps** are in milliseconds: seeks are accurate to about 1 ms there.
- **ALAC** depth is read from its magic cookie (symphonia reports none), so ALAC stays bit-perfect.
- **Truncated files** play what they contain, then end normally. Corrupt packets are skipped with a warning.
- **Errors.** `AccessDenied` added (unreadable file, revoked media permission); a directory is `InvalidArgument`.
- **Markers** carry `source_bits` and `resampling` so the callback applies D3.3 itself. After `request_flush`, the decoder must push a `Segment` at `flush_to` before any other marker: the callback drops every marker before that Segment (stale `End` included) and clears `stream_end`. The playhead stays frozen until that Segment arrives.
- **Underruns** render silence at once (there is no lookahead to ramp down) and the returning audio fades in; this replaces the D6 "ramp-down" wording.
- **Renderer safety.** Fades use an integer frame counter, so the level can never exceed 1.0; a non-finite or out-of-range gain is ignored; the sample is acquired before markers are applied (closes the two-ring ordering race on I3).
- **Fixtures.** flacenc 0.5.1 writes a non-conforming STREAMINFO minimum block size; test fixtures patch it (libFLAC files are unaffected). Codec fixtures come from `native/tests/fixtures/generate.sh`.

## Implementation notes (step 4, 2026-12-06)
- **Decoder protocol** (`decode/mod.rs`). Commands: `Play { token, path, start_frame }` (start, skip, or seek into another track; flushes), `Seek { of, token, frame }`, `SetNext { after, token, path }`, `NoNext { after }`, `Attach { token, writer }`, `Stop`. Events: `SegmentQueued`, `NeedNext { after }`, `NeedStream { token, format }`, `TrackFailed`, `SeekIgnored`, `Ended`.
- **Answers name their question** (`after`, `token`, `of`). An answer overtaken by a later `Play` is ignored, so a late `Attach` or `SetNext` can never move or replace the wrong track. `Seek` names a segment of the track it targets; if the decoder has already moved on, it replies `SeekIgnored` and control sends `Play` instead.
- **End after a flush.** The renderer discards up to the first `Segment` at or after `flush_to`, so an `End` pushed right after a flush (skip to an incompatible or missing last track) is preceded by a placeholder `Segment` with token `NO_TRACK` (`u16::MAX`, never assigned by control).
- **More than 8 channels** is refused as `UnsupportedChannelLayout` (by `negotiate` and by the decoder) and the track is skipped.
- **The decoder asks instead of being told.** Each time a track starts it sends `NeedNext`; when a track ends before the answer arrives, it waits rather than ending the queue. This removes the race between a short track ending and control's `SetNext`. A track that fails to open is reported and followed by another `NeedNext`, so broken files are skipped gaplessly.
- **Streams are requested, not pushed.** The decoder has no stream until control answers `NeedStream` with `Attach`. When the next track does not fit (rate or channels), it pushes `End(Reconfigure)` and asks again; `Ended` is sent only once the End marker is in the ring, so control can drain the old stream before attaching the new one. `Play` into an incompatible format follows the same path after the flush.
- **Every seek gets a new token**, so control can map tokens to (track, start frame) without ambiguity. A seek requested for a track the decoder has already finished must be sent as `Play`.
- **Negotiation types** live in `output/negotiate.rs` (re-exported from `output/mod.rs`). Mono plays as stereo only when the device has no mono configuration.
- **Gapless verified**: FLAC split off the block grid is bit-exact through the renderer; mixed FLAC/WAV share a stream; a rate change opens a second stream and continues gaplessly in it; MP3 (LAME tag) and Vorbis pairs play back at exactly the original length, aligned to the frame.

## Implementation notes (step 5, 2026-12-06)
- **First sound.** `output/cpal_backend.rs` lists devices, maps cpal configs to `DeviceCaps` (I16, I32, F32 only: cpal's ALSA I24 is 4-byte S24_LE and our `I24` is not a cpal sample type), and builds one typed stream per plan with `Renderer<T>` moved into the data callback. Device errors are reported through `SharedState::device_error`. Dev CLI: `examples/play.rs` (`--list`, `--device`).
- **The dev PC's ALC256 analog DAC only runs at 44.1 and 48 kHz** (codec node 0x02, `rates [0x60]`), although the codec's default PCM lists up to 192 kHz. Acceptance check (1) therefore uses 24-bit/48 kHz: measured on 2026-12-06, `hw_params` shows `format: S32_LE`, `rate: 48000 (48000/1)`, 0 underruns, 0 clipped samples, a two-file split played as exactly 288 000 frames, then a 44.1 kHz file reopened the device at 44 100 Hz.
- **Review fixes.**
  - cpal's recoverable errors (`Xrun`, `DeviceChanged`) are counted or ignored instead of stopping playback.
  - `UnsupportedConfig`/`InvalidInput` map to `UnsupportedFormat` and `PermissionDenied` to `AccessDenied`.
  - Devices are found by exact id before cpal's canonicalizing lookup.
  - Numeric `CARD=<n>` aliases are not listed, because the index changes on USB replug.
  - Waiting for the first data no longer fades in (the start of a stream is bit-exact from its first frame). Only a real underrun or a flush fades in.
  - Float PCM (including WAVE_FORMAT_EXTENSIBLE float) has no integer depth, so it is never reported bit-perfect on an integer output.
- **For step 7 (controller).**
  - Fall back to the default device when `hw:` is busy at open or reopen.
  - Retry with the next plan when the device rejects a negotiated combination (cpal's ALSA caps are a cartesian product, not checked combinations).
  - Wait for the device buffer to play out before closing a stream (`CpalStream::device_buffer_frames`).
  - Report bit-perfect per track, not per stream.
- **Latency.** `BufferSize::Default` gives a 16 384-frame period (341 ms at 48 kHz) on this codec, so pause and seek take up to about 0.7 s to be heard. To revisit in step 7 (a fixed buffer within the device's range).

## Implementation notes (step 6, 2026-12-10)
- **`decode/resample.rs`.** `StreamResampler` wraps rubato `Fft<f64>` (4096-frame blocks, BlackmanHarris2, `FixedSync::Input`). The delay is trimmed, so output frame k is input time `k * Rs / Ro`. `finish` produces exactly `round(n_in * Ro / Rs)` frames. Input is gathered into fixed blocks whatever the packet sizes, so consecutive tracks are bit-identical to their concatenation.
- **Measured quality (f64 path).** 218-222 dB SNR on a 1 kHz sine for 44.1<->48, 96->48 and 44.1->96 kHz, and -214 dB of aliasing residue for a 30 kHz tone taken from 96 to 44.1 kHz. The tests hold floors of 200 dB.
- **`decode/sink.rs`** (split out of the worker). It owns the stream's producer, pending markers, queued output and the resampler. A marker is pushed only once `write_pos` reaches its `at`, and frames are pushed up to the next marker, never past it. Track boundaries inside a resampled stream fall at `round(fed * Ro / Rs)`, so a future marker never sits in the ring where a flush could leave it stale.
- **`Attach { accepts: SourceRates }`.** `Only(Rs)` on desktop: the stream serves one source rate, resampled if the device lacks it, and another rate needs a new stream. `Any` under MixerRate: every rate shares the stream; a rate change finishes the old resampler exactly, and a track at the stream rate passes untouched.
- **Headroom.** A band-limited resampler overshoots full-scale content (Gibbs). The renderer clips at full scale and counts it (`clipped`). Tests use signals 12 dB below full scale, as music normally is.
- **Review fixes.**
  - A corrupt header claiming 1 Hz made rubato allocate gigabytes and abort the process. Files must now declare 4-768 kHz (`SAMPLE_RATES`), and `StreamResampler::new` refuses rate pairs whose output FFT exceeds 2^20 frames. Either case gives `UnsupportedFormat`, and the track is skipped.
  - `queue_end` queues the End even if the resampler flush fails, so the controller always sees the stream end.
- **Units for the controller (step 7).** `SegmentQueued.at` and the playhead count stream frames, while `start_frame` counts track frames. Track position = `start_frame + (playhead - at) * Rs / Ro`.
- **Known limit: answer `NeedNext` promptly.** While a resampled track waits for that answer, its last partial block (up to about 170 ms at 44.1 to 48 kHz) stays in the resampler, so the next same-rate track can continue it bit-exactly. `NeedNext` is sent when a track starts, so only tracks shorter than the controller's answer time are affected.
- **Test rig fix.** `decoder_coverage` rendered stale audio during a flush, starving the renderer into silence. This made one test flaky. It now renders frame by frame until new audio follows the flush point.
- **Verified on the dev PC.** A 24-bit/96 kHz pair played on the 48 kHz-only ALC256: `S32_LE` at 48 000 Hz, exactly 288 000 frames, 0 underruns, 0 clipped; reported not bit-perfect. A native 48 kHz file that follows is reported bit-perfect.

## Implementation notes (step 7, 2026-12-10)
- **Modules.** `engine/{mod,control,watch,output,events,queue}.rs`. `control.rs` holds the state machine and the API commands. `watch.rs` handles decoder events and the 25 ms watch of the callback's atomics. `output.rs` handles the device side.
- **Output traits.** `output/backend.rs` defines `DeviceProvider`, `OutputDevice` and `OutputStream`, implemented by `cpal_backend.rs` (`CpalProvider`) and by `null_device.rs` (`NullProvider`).
  - The null device is a paced thread, optionally faster than real time. It records the plans it opened and the samples it played, and can inject busy devices and device errors. It backs `tests/engine_flow.rs` and will back the debug-only `"null"` device (step 8).
- **Stale events.** Every decoder request gets a fresh token from `Queue`. Every jump forgets all tokens, so events about older tokens are ignored.
  - `Ended` carries no token, so control does not trust it. Stream ends are read from the callback's `stream_end`, which a flush or a new Segment clears. They count only once the decoder has sent an event about a post-jump token (proof that it handled the jump's flush), only when no flush is pending (R8), and only after the device buffer has played out.
  - The one exception is `Ended(EndOfQueue)` when no stream is open (every track failed): it is taken as is.
- **Jumps.**
  - Seek, skip and a new queue are soft: `DecoderCmd::Play { start_frame }` goes to the same decoder, which flushes with the 5 ms fade. This also covers a seek in a track the decoder has already moved past (gapless pre-buffer). `DecoderCmd::Seek` is kept for later use (scrubbing).
  - Stop then play, a device change and a device failure are hard: the stream is closed after its fade and a fresh decoder thread starts.
- **Fallbacks (from the step 5 notes).**
  - When the chosen device fails to open, the default device is used and an `Error` reports the original failure.
  - A rejected plan is retried without that sample format (up to 4 attempts).
  - On a device failure, the device is reopened at the heard position. A second failure within 5 s stops playback.
- **Deviation from D4.** `stream.play()` is called as soon as the stream opens, not once 200 ms are buffered. The renderer treats the wait for the first data as silence, not as an underrun, and it does not fade in, so nothing is lost.
- **Positions.** Track time is `start_frame + playhead * Rs / Ro`, so it is right while resampling (tested).
  - A seek emits the target position at once.
  - `TrackChanged` is emitted only when the heard queue item changes, so a seek is not a track change.
- **Review fixes (tests in `tests/engine_races.rs`).**
  - The callback now publishes `flush_done`, the last flush it handled. A stream end counts only when `flush_to <= flush_done`. The old `flush_to > read_pos` test missed a jump made after the last End had been reached (`flush_to == read_pos`), so a seek or a new queue in the final drain stopped playback.
  - The drain is timed only while the device plays, so pausing in the final drain keeps the tail.
  - Each jump resets the shown position to its target. A skip while paused used to keep the old track's position for "previous" and device changes.
  - Teardown clears `settled`, and a retired decoder is silenced through an `alive` flag and joined on a background thread. This fixed a late `Ended` after Stop, and a decoder stuck in I/O can no longer block control.
  - Skip and seek do nothing without a queue.
  - Segments carry their queue order. When the playhead jumps over segments (tracks shorter than one device period), `TrackChanged` is still emitted for each of them.
- **Verified on the dev PC (CLI now drives `Engine`).**
  - A 24/96 pair on the 48 kHz ALC256 played resampled and dithered at `S32_LE` 48 kHz.
  - A seek past the end skipped to the next track; pause and resume worked.
  - The next 48 kHz track was reported bit-perfect.

## Implementation notes (step 8, 2026-12-11)
- **Rust API.** `api/player.rs` validates the arguments (the Contracts limits), then queues a command for a lazily started `Engine` (`OnceLock`). `api/types.rs` mirrors the engine types for Dart.
  - `output/system.rs` (`SystemDevices`) offers cpal devices, plus the `"null"` device in debug builds only. On Android it reports `DeviceUnavailable` until step 9.
  - `frb_sink.rs` adapts `StreamSink` to `EventSink`. It sits outside `api/`, so the generator does not expose it.
- **Codegen quirks (FRB 2.13).** The generator scans the whole crate. Internal types that share a name with an API type are marked `#[frb(ignore)]`, and unit structs must be written `struct X {}`.
- **Dart side.** `features/player/` holds:
  - `PlayerEngine`, an interface so tests can use a fake engine;
  - `PlayerController`, a Riverpod `Notifier` over an immutable `PlayerViewState`. It subscribes on the first user action, so the engine never starts at app startup;
  - `PlayerScreen`, with `file_selector` for picking files and `engineErrorText` mapping error kinds to ARB strings (fr, en).
  - `AppColors.brandVioletDeep` (#5B3FD9) sits behind white text, because `brandViolet` gives only 4.4:1.
- **Tests.**
  - `test/features/player/player_screen_test.dart`: the controller against a fake engine, plus the French screen.
  - `integration_test/player_test.dart`: a WAV written by Dart plays on the `"null"` device through FRB, with the expected event order. Argument validation is checked too.
  - A Dart `StreamSubscription.cancel()` on the engine stream never completes, because the engine keeps its latest subscriber. Do not await it.
- **Startup.** First frame rasterized in 130-139 ms (profile, 3 runs), against 106-137 ms in Phase 0: no change, since the engine is not started.

## Implementation notes (step 9, 2026-12-11)
- **cpal on every target.** `SystemDevices` uses `CpalProvider` everywhere. On Android, `ensure_host_ready` refuses to touch cpal until the bootstrap has run (cpal's AAudio host panics without the context), `rate_policy()` returns `MixerRate`, and every AAudio device is `Shared`.
- **Bootstrap (`platform/`).** Raw `jni-sys` calls (`GetJavaVM`, `NewGlobalRef`) are enough; the `jni` crate is not needed. A mutex guards the one-time `ndk_context` setup, and a failed attempt can be retried. `mixer_rate_from` keeps 8-192 kHz (cpal's AAudio rate list stops at 192 kHz) and falls back to 48 kHz.
- **Default device.** AAudio does not list its default device (the one that follows the system routing), so `list_output_devices` adds it, and `CpalDevice::open` accepts its id (`aaudio:-1`). Plain ALSA without a sound server behaves the same.
- **Route changes.** `DeviceProvider::routine_disconnects` (true on Android): a disconnected stream means headphones or Bluetooth came or went. The engine reopens where playback was, in the same play or pause state, without an `Error` event. More than 4 route changes within 5 s count as a device failure. `ACTION_AUDIO_BECOMING_NOISY` pauses playback first (`nativeBecomingNoisy`), so unplugging headphones never plays out loud. Tests: `tests/engine_routes.rs`.
- **Drain.** cpal's AAudio `buffer_size()` reports one burst, while the client buffer, the mixer and Bluetooth hold up to about 300 ms more. The drain margin is 500 ms on Android (20 ms elsewhere), so the end of the last track is never cut.
- **Verified on the Redmi Note 11 Pro 5G (Android 13, mixer at 48 kHz).** `integration_test/device_output_test.dart` (run with `--dart-define=REAL_OUTPUT=true`) plays on the AAudio default device: 44.1 kHz comes out at 48 kHz F32, resampled by the engine; 48 kHz passes untouched; no error. The list shows the default device, the earpiece, the speaker and one more route. The bootstrap costs 9-12 ms at process start (6 ms `loadLibrary`, 3-5 ms mixer-rate query).
- **Fixed on the device.** The debug-only `"null"` device also claimed to be the default; `SystemDevices` now clears that flag.
- **Known limits (Phase 2).**
  - MixerRate uses the primary mixer's rate. USB DACs and Bluetooth have their own mixer threads, so Android may still resample on those routes, and `OutputInfo.resampling` reports only the engine's own resampling.
  - The device list includes routes such as the earpiece or telephony, AAudio ids change on reconnection, and the default device's name is cpal's English "Default Device". The device picker (Phase 2) must filter, map and localise these.
  - `TrackChanged` and `Position` arrive early by the output latency, which is larger on Bluetooth (D6).

## Risks and open questions
- **Q1. Android minimum version (owner decision; blocks step 9).** cpal 0.18 hard-links `libaaudio.so`. With minSdk below 26 the Android build fails to link (verified: NDK 28.2 has no stub below API 26), and the app could not load on Android 7.x anyway. The options are:
  - (a) Raise minSdk to 26 (Android 8.0). This is the recommendation for Phase 1: a single backend, at the cost of Android 7.0/7.1 devices.
  - (b) Keep Android 7 by adding an oboe or OpenSL ES backend behind `OutputBackend`.

  Related question: which Android version runs on the "2016-2017 entry-level" reference phone used for startup measurements?
- **Q2. Linux bit-perfect requires Direct mode.** PipeWire resamples everything to 48 kHz here. Direct `hw:` is bit-perfect, but it takes the card exclusively (other apps go silent on that card) and fails while PipeWire holds it. Should we expose it as an explicit "Direct output (exclusive)" choice? Shared users can set `default.clock.allowed-rates` themselves (documentation only).
- **R3. AAC/M4A is not gapless** in symphonia 0.6.1 (no iTunSMPB or edit-list trimming). The plan is to read iTunSMPB with lofty in Phase 2 and trim in `decode/source.rs` in Phase 3.
- **R4. No RT priority** for cpal's ALSA thread. This is mitigated by deep buffers; enable `realtime-dbus` (libdbus-1-dev and rtkit) only if the xrun counter shows a need.
- **R5. Young major versions.** symphonia 0.6 and cpal 0.18 are recent, and most online examples target 0.5 and 0.15. Versions are pinned by the committed `Cargo.lock`, and upgrades are deliberate.
- **R7. symphonia limits found in review:** chained Ogg streams stop at the first link (`ResetRequired` is not handled yet); VBR MP3 without a Xing/Info header is truncated by symphonia's length estimate (to report upstream); `total_frames` is only a hint for lossy files.
- **R8. Stale Segment at exactly `flush_to`.** If a gapless handoff queued `Segment(B)` and `End` at the same frame W (B has no audio at all), and the user skips before the callback reaches W, the callback may apply that stale `End` before the new `Segment` arrives: `stream_end` is set for one callback. Control (step 7) must only trust `stream_end` when no flush is pending (`flush_to <= read_pos`). A full fix needs a flush epoch in markers; not worth it for zero-length tracks unless step 7 shows otherwise.
- **R6. Out of Phase 1:**
  - Opus (needs libopus).
  - WASAPI exclusive mode.
  - CoreAudio rate switching.
  - Queue edits within 2 s of a pre-buffered boundary. The Phase 3 design is to flush and re-seek the current position behind 5 ms ramps.
