import '../../src/rust/api/player.dart' as rust;
import '../../src/rust/api/types.dart';

/// What the player screen needs from the audio engine. The Rust engine
/// implements it; tests substitute a fake.
abstract interface class PlayerEngine {
  /// Engine events. Subscribing starts the engine (never at app startup).
  Stream<EngineEvent> events();
  Future<void> setQueue(List<String> paths, {int startIndex = 0});
  Future<void> play();
  Future<void> pause();
  Future<void> skipNext();
  Future<void> skipPrevious();
  Future<void> seek(Duration position);
  Future<void> setVolume(double gain);
}

/// The Rust engine, through flutter_rust_bridge.
class RustPlayerEngine implements PlayerEngine {
  const RustPlayerEngine();

  @override
  Stream<EngineEvent> events() => rust.engineEvents();

  @override
  Future<void> setQueue(List<String> paths, {int startIndex = 0}) =>
      rust.setQueue(paths: paths, startIndex: startIndex, autoplay: true);

  @override
  Future<void> play() => rust.play();

  @override
  Future<void> pause() => rust.pause();

  @override
  Future<void> skipNext() => rust.skipNext();

  @override
  Future<void> skipPrevious() => rust.skipPrevious();

  @override
  Future<void> seek(Duration position) =>
      rust.seek(positionMs: position.inMilliseconds);

  @override
  Future<void> setVolume(double gain) => rust.setVolume(gain: gain);
}
