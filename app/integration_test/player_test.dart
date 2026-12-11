// End to end through flutter_rust_bridge (ADR-0001, step 8): a WAV file
// written here is played by the Rust engine on the debug-only "null"
// device, and the events arrive in the order the UI relies on.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:listen_to_me_now/src/rust/api/player.dart';
import 'package:listen_to_me_now/src/rust/api/types.dart';
import 'package:listen_to_me_now/src/rust/frb_generated.dart';

import 'wav.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  test('a WAV plays on the null device with the expected events', () async {
    final dir = await Directory.systemTemp.createTemp('ltmn_player_test');
    final wav = File('${dir.path}/tone.wav');
    await wav.writeAsBytes(sineWav(rate: 44100, seconds: 0.6));

    final events = <EngineEvent>[];
    final ended = Completer<void>();
    final subscription = engineEvents().listen((e) {
      events.add(e);
      if (e is EngineEvent_QueueEnded && !ended.isCompleted) ended.complete();
    });
    await setOutputDevice(deviceId: 'null');
    await setQueue(paths: [wav.path], startIndex: 0, autoplay: true);
    await ended.future.timeout(const Duration(seconds: 20));
    await Future<void>.delayed(const Duration(milliseconds: 200));
    // The engine keeps its latest subscriber open (D8): do not wait for
    // the Rust side to close the stream.
    unawaited(subscription.cancel());
    await dir.delete(recursive: true);

    final track = events.whereType<EngineEvent_TrackChanged>().single;
    expect(track.queueIndex, 0);
    expect(track.track.sampleRate, 44100);
    expect(track.track.bitsPerSample, 16);
    expect(track.track.durationMs, 600);

    final output = events.whereType<EngineEvent_OutputChanged>().first.output;
    expect(output.deviceName, contains('Null'));
    expect(output.path, OutputPath.shared);
    expect(output.sampleRate, 44100);

    final positions = events
        .whereType<EngineEvent_Position>()
        .map((e) => e.positionMs)
        .toList();
    expect(positions, isNotEmpty);
    for (var i = 1; i < positions.length; i++) {
      expect(positions[i], greaterThanOrEqualTo(positions[i - 1]));
    }
    expect(positions.last, greaterThan(300));

    final states = events
        .whereType<EngineEvent_StateChanged>()
        .map((e) => e.state)
        .toList();
    expect(
      states,
      containsAllInOrder([
        PlaybackState.buffering,
        PlaybackState.playing,
        PlaybackState.stopped,
      ]),
    );
    expect(events.whereType<EngineEvent_Error>(), isEmpty);
  });

  test('invalid arguments are refused before reaching the engine', () async {
    await expectLater(
      setQueue(paths: ['relative.flac'], startIndex: 0, autoplay: true),
      throwsA(
        isA<EngineError>().having(
          (e) => e.kind,
          'kind',
          EngineErrorKind.invalidArgument,
        ),
      ),
    );
    await expectLater(setVolume(gain: 1.5), throwsA(isA<EngineError>()));
  });
}
