import 'package:flutter_localizations/flutter_localizations.dart'
    show GlobalWidgetsLocalizations;
import 'package:cupertino_ui/cupertino_ui.dart'
    show GlobalCupertinoLocalizations;
import 'package:material_ui/material_ui.dart';

import 'core/theme/app_colors.dart';
import 'l10n/app_localizations.dart';
import 'src/rust/api/engine.dart';

class ListenToMeNowApp extends StatelessWidget {
  const ListenToMeNowApp({super.key});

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
      localizationsDelegates: const [
        AppLocalizations.delegate,
        GlobalMaterialLocalizations.delegate,
        GlobalWidgetsLocalizations.delegate,
        GlobalCupertinoLocalizations.delegate,
      ],
      supportedLocales: AppLocalizations.supportedLocales,
      home: const _HomeScreen(),
    );
  }
}

/// Phase 0 placeholder screen: proves the Dart -> Rust call works.
class _HomeScreen extends StatelessWidget {
  const _HomeScreen();

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context);
    final textTheme = Theme.of(context).textTheme;
    return Scaffold(
      body: Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(l10n.appTitle, style: textTheme.headlineMedium),
            const SizedBox(height: 8),
            Text(
              l10n.engineVersion(engineVersion()),
              key: const Key('engineVersion'),
              style: textTheme.bodyMedium,
            ),
          ],
        ),
      ),
    );
  }
}
