import 'package:flutter_localizations/flutter_localizations.dart'
    show GlobalWidgetsLocalizations;
import 'package:cupertino_ui/cupertino_ui.dart'
    show GlobalCupertinoLocalizations;
import 'package:material_ui/material_ui.dart';

import 'core/theme/app_colors.dart';
import 'l10n/app_localizations.dart';
import 'features/player/player_screen.dart';

/// Every localization the app needs (also used by widget tests).
const appLocalizationsDelegates = <LocalizationsDelegate<Object>>[
  AppLocalizations.delegate,
  GlobalMaterialLocalizations.delegate,
  GlobalWidgetsLocalizations.delegate,
  GlobalCupertinoLocalizations.delegate,
];

class ListenToMeNowApp extends StatelessWidget {
  const ListenToMeNowApp({super.key, this.locale});

  /// Forces a language (tests); `null` follows the system.
  final Locale? locale;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      onGenerateTitle: (context) => AppLocalizations.of(context).appTitle,
      debugShowCheckedModeBanner: false,
      theme: ThemeData(
        brightness: Brightness.dark,
        scaffoldBackgroundColor: AppColors.night,
        colorScheme: ColorScheme.fromSeed(
          seedColor: AppColors.brandViolet,
          brightness: Brightness.dark,
          surface: AppColors.night,
        ),
      ),
      localizationsDelegates: appLocalizationsDelegates,
      locale: locale,
      supportedLocales: AppLocalizations.supportedLocales,
      home: const PlayerScreen(),
    );
  }
}
