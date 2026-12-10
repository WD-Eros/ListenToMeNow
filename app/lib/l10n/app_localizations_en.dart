// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class AppLocalizationsEn extends AppLocalizations {
  AppLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get appTitle => 'Listen To Me Now';

  @override
  String engineVersion(String version) {
    return 'Audio engine $version';
  }

  @override
  String get playerOpenFiles => 'Open music files';

  @override
  String get playerAudioFiles => 'Audio files';

  @override
  String get playerEmpty => 'Choose some music files to start listening.';

  @override
  String get playerPlay => 'Play';

  @override
  String get playerPause => 'Pause';

  @override
  String get playerNext => 'Next track';

  @override
  String get playerPrevious => 'Previous track';

  @override
  String get playerVolume => 'Volume';

  @override
  String get playerLoading => 'Loading…';

  @override
  String playerTrackOf(int index, int count) {
    return 'Track $index of $count';
  }

  @override
  String get outputDirect => 'Direct output';

  @override
  String get outputShared => 'Shared output';

  @override
  String get outputBitPerfect => 'Bit-perfect';

  @override
  String get outputResampled => 'Resampled';

  @override
  String get outputDithered => 'Dithered';

  @override
  String outputDetails(String device, String rate, String format) {
    return '$device · $rate kHz · $format';
  }

  @override
  String trackDetails(String codec, String rate, String bits) {
    return '$codec · $rate kHz · $bits';
  }

  @override
  String get trackLossy => 'compressed';

  @override
  String trackBits(int bits) {
    return '$bits bits';
  }

  @override
  String get errorDismiss => 'Dismiss';

  @override
  String get errorInvalidArgument => 'This request could not be handled.';

  @override
  String get errorFileNotFound => 'A file could not be found. It was skipped.';

  @override
  String get errorAccessDenied =>
      'A file could not be read (access denied). It was skipped.';

  @override
  String get errorUnsupportedFormat =>
      'A file\'s format is not supported. It was skipped.';

  @override
  String get errorDecodeFailed => 'A file seems damaged. It was skipped.';

  @override
  String get errorUnsupportedChannelLayout =>
      'A file has too many channels. It was skipped.';

  @override
  String get errorDeviceUnavailable => 'The audio output is unavailable.';

  @override
  String get errorDeviceBusy =>
      'The chosen audio output is busy. The default output is used instead.';

  @override
  String get errorEngineUnavailable => 'The audio engine stopped.';

  @override
  String get errorInternal => 'Something went wrong in the audio engine.';
}
