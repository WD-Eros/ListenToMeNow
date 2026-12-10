import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'app_localizations_en.dart';
import 'app_localizations_fr.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of AppLocalizations
/// returned by `AppLocalizations.of(context)`.
///
/// Applications need to include `AppLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/app_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: AppLocalizations.localizationsDelegates,
///   supportedLocales: AppLocalizations.supportedLocales,
///   home: MyApplicationHome(),
/// );
/// ```
///
/// ## Update pubspec.yaml
///
/// Please make sure to update your pubspec.yaml to include the following
/// packages:
///
/// ```yaml
/// dependencies:
///   # Internationalization support.
///   flutter_localizations:
///     sdk: flutter
///   intl: any # Use the pinned version from flutter_localizations
///
///   # Rest of dependencies
/// ```
///
/// ## iOS Applications
///
/// iOS applications define key application metadata, including supported
/// locales, in an Info.plist file that is built into the application bundle.
/// To configure the locales supported by your app, you’ll need to edit this
/// file.
///
/// First, open your project’s ios/Runner.xcworkspace Xcode workspace file.
/// Then, in the Project Navigator, open the Info.plist file under the Runner
/// project’s Runner folder.
///
/// Next, select the Information Property List item, select Add Item from the
/// Editor menu, then select Localizations from the pop-up menu.
///
/// Select and expand the newly-created Localizations item then, for each
/// locale your application supports, add a new item and select the locale
/// you wish to add from the pop-up menu in the Value field. This list should
/// be consistent with the languages listed in the AppLocalizations.supportedLocales
/// property.
abstract class AppLocalizations {
  AppLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static AppLocalizations of(BuildContext context) {
    return Localizations.of<AppLocalizations>(context, AppLocalizations)!;
  }

  static const LocalizationsDelegate<AppLocalizations> delegate =
      _AppLocalizationsDelegate();

  /// A list of this localizations delegate along with the default localizations
  /// delegates.
  ///
  /// Returns a list of localizations delegates containing this delegate along with
  /// GlobalMaterialLocalizations.delegates.
  ///
  /// Additional delegates can be added by appending to this list in
  /// MaterialApp. This list does not have to be used at all if a custom list
  /// of delegates is preferred or required.
  static const List<LocalizationsDelegate<dynamic>> localizationsDelegates =
      <LocalizationsDelegate<dynamic>>[
        delegate,
        ...GlobalMaterialLocalizations.delegates,
      ];

  /// A list of this localizations delegate's supported locales.
  static const List<Locale> supportedLocales = <Locale>[
    Locale('en'),
    Locale('fr'),
  ];

  /// Application name shown in the window title and home screen.
  ///
  /// In en, this message translates to:
  /// **'Listen To Me Now'**
  String get appTitle;

  /// Shows the version reported by the Rust audio engine.
  ///
  /// In en, this message translates to:
  /// **'Audio engine {version}'**
  String engineVersion(String version);

  /// No description provided for @playerOpenFiles.
  ///
  /// In en, this message translates to:
  /// **'Open music files'**
  String get playerOpenFiles;

  /// No description provided for @playerAudioFiles.
  ///
  /// In en, this message translates to:
  /// **'Audio files'**
  String get playerAudioFiles;

  /// No description provided for @playerEmpty.
  ///
  /// In en, this message translates to:
  /// **'Choose some music files to start listening.'**
  String get playerEmpty;

  /// No description provided for @playerPlay.
  ///
  /// In en, this message translates to:
  /// **'Play'**
  String get playerPlay;

  /// No description provided for @playerPause.
  ///
  /// In en, this message translates to:
  /// **'Pause'**
  String get playerPause;

  /// No description provided for @playerNext.
  ///
  /// In en, this message translates to:
  /// **'Next track'**
  String get playerNext;

  /// No description provided for @playerPrevious.
  ///
  /// In en, this message translates to:
  /// **'Previous track'**
  String get playerPrevious;

  /// No description provided for @playerVolume.
  ///
  /// In en, this message translates to:
  /// **'Volume'**
  String get playerVolume;

  /// No description provided for @playerLoading.
  ///
  /// In en, this message translates to:
  /// **'Loading…'**
  String get playerLoading;

  /// No description provided for @playerTrackOf.
  ///
  /// In en, this message translates to:
  /// **'Track {index} of {count}'**
  String playerTrackOf(int index, int count);

  /// No description provided for @outputDirect.
  ///
  /// In en, this message translates to:
  /// **'Direct output'**
  String get outputDirect;

  /// No description provided for @outputShared.
  ///
  /// In en, this message translates to:
  /// **'Shared output'**
  String get outputShared;

  /// No description provided for @outputBitPerfect.
  ///
  /// In en, this message translates to:
  /// **'Bit-perfect'**
  String get outputBitPerfect;

  /// No description provided for @outputResampled.
  ///
  /// In en, this message translates to:
  /// **'Resampled'**
  String get outputResampled;

  /// No description provided for @outputDithered.
  ///
  /// In en, this message translates to:
  /// **'Dithered'**
  String get outputDithered;

  /// No description provided for @outputDetails.
  ///
  /// In en, this message translates to:
  /// **'{device} · {rate} kHz · {format}'**
  String outputDetails(String device, String rate, String format);

  /// No description provided for @trackDetails.
  ///
  /// In en, this message translates to:
  /// **'{codec} · {rate} kHz · {bits}'**
  String trackDetails(String codec, String rate, String bits);

  /// No description provided for @trackLossy.
  ///
  /// In en, this message translates to:
  /// **'compressed'**
  String get trackLossy;

  /// No description provided for @trackBits.
  ///
  /// In en, this message translates to:
  /// **'{bits} bits'**
  String trackBits(int bits);

  /// No description provided for @errorDismiss.
  ///
  /// In en, this message translates to:
  /// **'Dismiss'**
  String get errorDismiss;

  /// No description provided for @errorInvalidArgument.
  ///
  /// In en, this message translates to:
  /// **'This request could not be handled.'**
  String get errorInvalidArgument;

  /// No description provided for @errorFileNotFound.
  ///
  /// In en, this message translates to:
  /// **'A file could not be found. It was skipped.'**
  String get errorFileNotFound;

  /// No description provided for @errorAccessDenied.
  ///
  /// In en, this message translates to:
  /// **'A file could not be read (access denied). It was skipped.'**
  String get errorAccessDenied;

  /// No description provided for @errorUnsupportedFormat.
  ///
  /// In en, this message translates to:
  /// **'A file\'s format is not supported. It was skipped.'**
  String get errorUnsupportedFormat;

  /// No description provided for @errorDecodeFailed.
  ///
  /// In en, this message translates to:
  /// **'A file seems damaged. It was skipped.'**
  String get errorDecodeFailed;

  /// No description provided for @errorUnsupportedChannelLayout.
  ///
  /// In en, this message translates to:
  /// **'A file has too many channels. It was skipped.'**
  String get errorUnsupportedChannelLayout;

  /// No description provided for @errorDeviceUnavailable.
  ///
  /// In en, this message translates to:
  /// **'The audio output is unavailable.'**
  String get errorDeviceUnavailable;

  /// No description provided for @errorDeviceBusy.
  ///
  /// In en, this message translates to:
  /// **'The chosen audio output is busy. The default output is used instead.'**
  String get errorDeviceBusy;

  /// No description provided for @errorEngineUnavailable.
  ///
  /// In en, this message translates to:
  /// **'The audio engine stopped.'**
  String get errorEngineUnavailable;

  /// No description provided for @errorInternal.
  ///
  /// In en, this message translates to:
  /// **'Something went wrong in the audio engine.'**
  String get errorInternal;
}

class _AppLocalizationsDelegate
    extends LocalizationsDelegate<AppLocalizations> {
  const _AppLocalizationsDelegate();

  @override
  Future<AppLocalizations> load(Locale locale) {
    return SynchronousFuture<AppLocalizations>(lookupAppLocalizations(locale));
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'fr'].contains(locale.languageCode);

  @override
  bool shouldReload(_AppLocalizationsDelegate old) => false;
}

AppLocalizations lookupAppLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return AppLocalizationsEn();
    case 'fr':
      return AppLocalizationsFr();
  }

  throw FlutterError(
    'AppLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
