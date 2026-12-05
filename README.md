# Listen To Me Now

*[Lire en français](README.fr.md)*

> Working title. Early development: nothing is usable yet.

A **local** music player that opens instantly, respects your files bit for bit, and is a pleasure to come back to, with a hidden toolbox for sound engineers.

## Principles

1. **Instant start**: first usable screen in under 1 s on a PC, under 2 s on a 2016–2017 entry-level Android phone.
2. **Faithful playback**: bit-perfect when possible, 64-bit float internal processing, no unnecessary resampling, no fake "enhancement".
3. **Simple by default, powerful on demand**: technical tools live in an opt-in *Sound Engineer mode*.
4. **Delight without manipulation**: colors from the album art, a yearly recap, small surprises. No guilt-trip notifications, streaks or fake counters.
5. **Everything stays on your device**: no telemetry, no account, local statistics.

## Platforms

Windows 10+, Linux (x64, arm64), Android 8+, iOS 15+.

## Stack

- **UI**: [Flutter](https://flutter.dev) (Dart), Impeller renderer.
- **Audio engine**: Rust (`symphonia`, `cpal`, `rubato`, `lofty`, `rusqlite`), connected through [`flutter_rust_bridge`](https://github.com/fzyzcjy/flutter_rust_bridge).

## Repository layout

```
app/      Flutter application (UI)
native/   Rust crate: audio engine, library scan, database, analysis
docs/     Roadmap and architecture decisions
```

## Building (Linux)

Requirements: Flutter (stable), Rust (stable), and the Linux build tools:

```sh
sudo apt install clang cmake ninja-build pkg-config libgtk-3-dev libasound2-dev libstdc++-12-dev
cargo install flutter_rust_bridge_codegen
```

Then:

```sh
cd app
flutter run -d linux                       # run the app
flutter test integration_test -d linux     # integration tests
cd ../native && cargo test                 # engine tests
```

After changing the Rust API in `native/src/api/`, regenerate the bindings from `app/` with `flutter_rust_bridge_codegen generate`.

## Roadmap

See [docs/ROADMAP.md](docs/ROADMAP.md) (in French).

## License

[GPL-3.0](LICENSE). You may use, modify and redistribute this software; modified versions you distribute must stay open source under the same license.
