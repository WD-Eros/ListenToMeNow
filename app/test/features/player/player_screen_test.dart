import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:listen_to_me_now/app.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:listen_to_me_now/l10n/app_localizations.dart';
import 'package:listen_to_me_now/features/player/player_screen.dart';
import 'package:material_ui/material_ui.dart';
import 'package:listen_to_me_now/features/player/player_controller.dart';
import 'package:listen_to_me_now/features/player/player_engine.dart';
import 'package:listen_to_me_now/features/player/player_widgets.dart';
import 'package:listen_to_me_now/src/rust/api/types.dart';

/// Records commands; the test pushes engine events by hand.
class FakeEngine implements PlayerEngine {
  final events$ = StreamController<EngineEvent>.broadcast();
  final calls = <String>[];
  int subscriptions = 0;

  @override
  Stream<EngineEvent> events() {
    subscriptions++;
    return events$.stream;
  }

  @override
  Future<void> setQueue(List<String> paths, {int startIndex = 0}) async =>
      calls.add('setQueue ${paths.join(',')} $startIndex');
  @override
  Future<void> play() async => calls.add('play');
  @override
  Future<void> pause() async => calls.add('pause');
  @override
  Future<void> skipNext() async => calls.add('next');
  @override
  Future<void> skipPrevious() async => calls.add('previous');
  @override
  Future<void> seek(Duration position) async =>
      calls.add('seek ${position.inMilliseconds}');
  @override
  Future<void> setVolume(double gain) async => calls.add('volume $gain');
}

const _track = TrackInfo(
  path: '/music/Album/01 Intro.flac',
  codec: 'flac',
  sampleRate: 96000,
  bitsPerSample: 24,
  channels: 2,
  durationMs: 180000,
);

const _bitPerfect = OutputInfo(
  deviceName: 'ALC256',
  path: OutputPath.direct,
  sampleRate: 96000,
  sampleFormat: OutputSampleFormat.i32,
  resampling: false,
  dithering: false,
  bitPerfect: true,
);

void main() {
  late FakeEngine engine;
  late ProviderContainer container;

  setUp(() {
    engine = FakeEngine();
    container = ProviderContainer(
      overrides: [
        playerEngineProvider.overrideWithValue(engine),
        engineVersionProvider.overrideWithValue('9.9.9'),
      ],
    );
  });
  tearDown(() => container.dispose());

  PlayerController controller() => container.read(playerProvider.notifier);

  Future<void> push(EngineEvent event) async {
    engine.events$.add(event);
    await Future<void>.delayed(Duration.zero);
  }

  test('the engine is not contacted before the first user action', () {
    expect(container.read(playerProvider).queue, isEmpty);
    expect(engine.subscriptions, 0);
  });

  test('opening files subscribes once and sends the queue', () async {
    await controller().openFiles(['/a.flac', '/b.flac']);
    await controller().openFiles(['/c.flac']);
    expect(engine.subscriptions, 1);
    expect(engine.calls, ['setQueue /a.flac,/b.flac 0', 'setQueue /c.flac 0']);
    expect(container.read(playerProvider).queue, ['/c.flac']);
  });

  test('engine events become screen state', () async {
    await controller().openFiles(['/a.flac', '/b.flac']);
    await push(const EngineEvent.stateChanged(state: PlaybackState.playing));
    await push(const EngineEvent.trackChanged(queueIndex: 1, track: _track));
    await push(const EngineEvent.position(queueIndex: 1, positionMs: 4200));
    await push(const EngineEvent.outputChanged(output: _bitPerfect));
    final s = container.read(playerProvider);
    expect(s.isPlaying, isTrue);
    expect(s.index, 1);
    expect(s.position, const Duration(milliseconds: 4200));
    expect(s.duration, const Duration(minutes: 3));
    expect(s.output?.bitPerfect, isTrue);
    await push(
      const EngineEvent.error(
        kind: EngineErrorKind.fileNotFound,
        message: 'gone',
        queueIndex: 0,
      ),
    );
    expect(
      container.read(playerProvider).lastError,
      EngineErrorKind.fileNotFound,
    );
    controller().dismissError();
    expect(container.read(playerProvider).lastError, isNull);
  });

  test('play/pause follows the engine state', () async {
    await controller().openFiles(['/a.flac']);
    await push(const EngineEvent.stateChanged(state: PlaybackState.playing));
    await controller().togglePlay();
    await push(const EngineEvent.stateChanged(state: PlaybackState.paused));
    await controller().togglePlay();
    expect(engine.calls.skip(1), ['pause', 'play']);
  });

  test('without a queue, transport does nothing', () async {
    await controller().togglePlay();
    expect(engine.calls, isEmpty);
  });

  test('time and rate formatting', () {
    expect(formatTime(const Duration(seconds: 187)), '3:07');
    expect(formatTime(const Duration(seconds: 3723)), '1:02:03');
    expect(formatKhz(44100), '44.1');
    expect(formatKhz(48000), '48');
  });

  testWidgets(
    'the screen shows the track, the bit-perfect flag and errors in French',
    (tester) async {
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(
            locale: Locale('fr'),
            localizationsDelegates: appLocalizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            home: PlayerScreen(),
          ),
        ),
      );
      expect(
        find.text("Choisis des morceaux pour commencer l'écoute."),
        findsOneWidget,
      );
      expect(find.text('Moteur audio 9.9.9'), findsOneWidget);
      await tester.runAsync(() async {
        await controller().openFiles(['/music/Album/01 Intro.flac', '/b.flac']);
        await push(
          const EngineEvent.trackChanged(queueIndex: 0, track: _track),
        );
        await push(const EngineEvent.outputChanged(output: _bitPerfect));
        await push(
          const EngineEvent.error(
            kind: EngineErrorKind.deviceBusy,
            message: 'busy',
            queueIndex: null,
          ),
        );
      });
      await tester.pump();
      expect(find.text('01 Intro'), findsOneWidget);
      expect(find.text('Morceau 1 sur 2'), findsOneWidget);
      expect(find.text('FLAC · 96 kHz · 24 bits'), findsOneWidget);
      expect(find.byKey(const Key('bitPerfect')), findsOneWidget);
      expect(find.text('Sortie directe'), findsOneWidget);
      expect(find.textContaining('est occupée'), findsOneWidget);
      await tester.tap(find.text('Fermer'));
      await tester.pump();
      expect(find.byKey(const Key('errorText')), findsNothing);
    },
  );
}
