import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../src/rust/api/engine.dart' as rust_engine;
import '../../src/rust/api/types.dart';
import 'player_engine.dart';
import 'player_state.dart';

final playerEngineProvider = Provider<PlayerEngine>(
  (ref) => const RustPlayerEngine(),
);

/// The Rust engine's version (a cheap synchronous call).
final engineVersionProvider = Provider<String>(
  (ref) => rust_engine.engineVersion(),
);

final playerProvider = NotifierProvider<PlayerController, PlayerViewState>(
  PlayerController.new,
);

/// Turns user actions into engine commands, and engine events into
/// screen state. The engine is only contacted on the first user action.
class PlayerController extends Notifier<PlayerViewState> {
  StreamSubscription<EngineEvent>? _events;

  PlayerEngine get _engine => ref.read(playerEngineProvider);

  @override
  PlayerViewState build() {
    ref.onDispose(() => _events?.cancel());
    return const PlayerViewState();
  }

  Future<void> openFiles(List<String> paths) async {
    if (paths.isEmpty) return;
    _subscribe();
    state = PlayerViewState(
      queue: List.unmodifiable(paths),
      volume: state.volume,
    );
    await _run(() => _engine.setQueue(paths));
  }

  Future<void> togglePlay() async {
    if (state.queue.isEmpty) return;
    await _run(state.isPlaying ? _engine.pause : _engine.play);
  }

  Future<void> next() => _run(_engine.skipNext);

  Future<void> previous() => _run(_engine.skipPrevious);

  Future<void> seek(Duration position) async {
    state = state.copyWith(position: position);
    await _run(() => _engine.seek(position));
  }

  Future<void> setVolume(double gain) async {
    state = state.copyWith(volume: gain);
    await _run(() => _engine.setVolume(gain));
  }

  void dismissError() => state = state.copyWith(clearError: true);

  void _subscribe() {
    _events ??= _engine.events().listen(
      _onEvent,
      onError: (Object error) => _onFailure(error),
    );
  }

  Future<void> _run(Future<void> Function() command) async {
    try {
      await command();
    } on EngineError catch (error) {
      _onFailure(error);
    }
  }

  void _onFailure(Object error) {
    final kind = error is EngineError ? error.kind : EngineErrorKind.internal;
    state = state.copyWith(lastError: kind);
  }

  void _onEvent(EngineEvent event) {
    state = switch (event) {
      EngineEvent_StateChanged(:final state) => this.state.copyWith(
        playback: state,
      ),
      EngineEvent_TrackChanged(:final queueIndex, :final track) =>
        state.copyWith(
          index: queueIndex,
          track: track,
          position: Duration.zero,
        ),
      EngineEvent_Position(:final queueIndex, :final positionMs) =>
        state.copyWith(
          index: queueIndex,
          position: Duration(milliseconds: positionMs),
        ),
      EngineEvent_OutputChanged(:final output) => state.copyWith(
        output: output,
      ),
      EngineEvent_QueueEnded() => state.copyWith(position: Duration.zero),
      EngineEvent_Error(:final kind) => state.copyWith(lastError: kind),
    };
  }
}
