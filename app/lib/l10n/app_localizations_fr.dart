// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for French (`fr`).
class AppLocalizationsFr extends AppLocalizations {
  AppLocalizationsFr([String locale = 'fr']) : super(locale);

  @override
  String get appTitle => 'Listen To Me Now';

  @override
  String engineVersion(String version) {
    return 'Moteur audio $version';
  }

  @override
  String get playerOpenFiles => 'Ouvrir des morceaux';

  @override
  String get playerAudioFiles => 'Fichiers audio';

  @override
  String get playerEmpty => 'Choisis des morceaux pour commencer l\'écoute.';

  @override
  String get playerPlay => 'Lecture';

  @override
  String get playerPause => 'Pause';

  @override
  String get playerNext => 'Morceau suivant';

  @override
  String get playerPrevious => 'Morceau précédent';

  @override
  String get playerVolume => 'Volume';

  @override
  String get playerLoading => 'Chargement…';

  @override
  String playerTrackOf(int index, int count) {
    return 'Morceau $index sur $count';
  }

  @override
  String get outputDirect => 'Sortie directe';

  @override
  String get outputShared => 'Sortie partagée';

  @override
  String get outputBitPerfect => 'Bit-perfect';

  @override
  String get outputResampled => 'Rééchantillonné';

  @override
  String get outputDithered => 'Avec dither';

  @override
  String outputDetails(String device, String rate, String format) {
    return '$device · $rate kHz · $format';
  }

  @override
  String trackDetails(String codec, String rate, String bits) {
    return '$codec · $rate kHz · $bits';
  }

  @override
  String get trackLossy => 'compressé';

  @override
  String trackBits(int bits) {
    return '$bits bits';
  }

  @override
  String get errorDismiss => 'Fermer';

  @override
  String get errorInvalidArgument => 'Cette demande n\'a pas pu être traitée.';

  @override
  String get errorFileNotFound => 'Un fichier est introuvable. Il a été passé.';

  @override
  String get errorAccessDenied =>
      'Un fichier n\'a pas pu être lu (accès refusé). Il a été passé.';

  @override
  String get errorUnsupportedFormat =>
      'Le format d\'un fichier n\'est pas pris en charge. Il a été passé.';

  @override
  String get errorDecodeFailed => 'Un fichier semble abîmé. Il a été passé.';

  @override
  String get errorUnsupportedChannelLayout =>
      'Un fichier a trop de canaux. Il a été passé.';

  @override
  String get errorDeviceUnavailable => 'La sortie audio est indisponible.';

  @override
  String get errorDeviceBusy =>
      'La sortie audio choisie est occupée. La sortie par défaut est utilisée.';

  @override
  String get errorEngineUnavailable => 'Le moteur audio s\'est arrêté.';

  @override
  String get errorInternal => 'Un problème est survenu dans le moteur audio.';
}
