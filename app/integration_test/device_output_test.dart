// Plays through the platform's real audio output (ADR-0001, steps 9 and
// 10): AAudio on Android, ALSA on Linux. Needs a sound device, so it only
// runs on request:
//   flutter test integration_test/device_output_test.dart \
//     --dart-define=REAL_OUTPUT=true -d <device>

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:listen_to_me_now/src/rust/api/player.dart';
import 'package:listen_to_me_now/src/rust/api/types.dart';
import 'package:listen_to_me_now/src/rust/frb_generated.dart';

import 'wav.dart';

const realOutput = bool.fromEnvironment('REAL_OUTPUT');

/// Plays `wav` on the default device; returns every event until the end.
Future<List<EngineEvent>> playToEnd(File wav) async {
  final events = <EngineEvent>[];
  final ended = Completer<void>();
  final subscription = engineEvents().listen((e) {
    events.add(e);
    if (e is EngineEvent_QueueEnded && !ended.isCompleted) ended.complete();
  });
  await setQueue(paths: [wav.path], startIndex: 0, autoplay: true);
  await ended.future.timeout(const Duration(seconds: 20));
  unawaited(subscription.cancel()); // the engine keeps it open (D8)
  return events;
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  test('the default device is listed and plays at the expected rate', () async {
    final devices = await listOutputDevices();
    expect(devices.where((d) => d.isDefault), hasLength(1));

    final dir = await Directory.systemTemp.createTemp('ltmn_device_test');
    await setOutputDevice(deviceId: null);
    for (final rate in [44100, 48000]) {
      final wav = File('${dir.path}/tone_$rate.wav');
      await wav.writeAsBytes(sineWav(rate: rate, seconds: 1.5));
      final events = await playToEnd(wav);

      expect(events.whereType<EngineEvent_Error>(), isEmpty);
      // A new subscriber first gets the previous track's output replayed
      // (D8): the last report is this track's.
      final output = events.whereType<EngineEvent_OutputChanged>().last.output;
      // Reported on the device log, for the ADR.
      // ignore: avoid_print
      print(
        '$rate Hz -> ${output.deviceName}: ${output.sampleRate} Hz '
        '${output.sampleFormat} resampling=${output.resampling} '
        'dithering=${output.dithering} bitPerfect=${output.bitPerfect}',
      );
      expect(output.path, OutputPath.shared);
      expect(output.bitPerfect, isFalse);
      if (Platform.isAndroid) {
        // MixerRate (D4): the engine resamples, never Android.
        expect(output.resampling, output.sampleRate != rate);
      }
      final last = events.whereType<EngineEvent_Position>().last.positionMs;
      expect(last, greaterThan(1200));
    }
    await dir.delete(recursive: true);
  }, skip: realOutput ? false : 'needs a sound device: REAL_OUTPUT=true');
}
