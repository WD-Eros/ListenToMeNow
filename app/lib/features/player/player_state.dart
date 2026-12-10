import '../../src/rust/api/types.dart';

/// Everything the player screen shows. Immutable: every change is a copy.
class PlayerViewState {
  const PlayerViewState({
    this.queue = const [],
    this.playback = PlaybackState.idle,
    this.index,
    this.track,
    this.position = Duration.zero,
    this.output,
    this.volume = 1.0,
    this.lastError,
  });

  final List<String> queue;
  final PlaybackState playback;

  /// Queue index of the track being heard.
  final int? index;
  final TrackInfo? track;
  final Duration position;
  final OutputInfo? output;
  final double volume;
  final EngineErrorKind? lastError;

  bool get isPlaying =>
      playback == PlaybackState.playing || playback == PlaybackState.buffering;

  Duration? get duration {
    final ms = track?.durationMs;
    return ms == null ? null : Duration(milliseconds: ms);
  }

  PlayerViewState copyWith({
    List<String>? queue,
    PlaybackState? playback,
    int? index,
    TrackInfo? track,
    Duration? position,
    OutputInfo? output,
    double? volume,
    EngineErrorKind? lastError,
    bool clearError = false,
  }) {
    return PlayerViewState(
      queue: queue ?? this.queue,
      playback: playback ?? this.playback,
      index: index ?? this.index,
      track: track ?? this.track,
      position: position ?? this.position,
      output: output ?? this.output,
      volume: volume ?? this.volume,
      lastError: clearError ? null : (lastError ?? this.lastError),
    );
  }
}
