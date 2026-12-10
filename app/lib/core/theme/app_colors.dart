import 'package:material_ui/material_ui.dart';

/// Brand colors. See docs/ROADMAP.md (Design).
abstract final class AppColors {
  /// Default dark background ("night").
  static const night = Color(0xFF0E0F1A);

  /// Brand accent gradient, used when there is no album art.
  static const brandViolet = Color(0xFF7C5CFF);
  static const brandCoral = Color(0xFFFF5C8A);

  /// Deeper violet behind white text (6.6:1, WCAG AA; brandViolet is 4.4:1).
  static const brandVioletDeep = Color(0xFF5B3FD9);
}
