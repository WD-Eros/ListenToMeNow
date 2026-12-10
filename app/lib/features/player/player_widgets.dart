import 'package:material_ui/material_ui.dart';

import '../../core/theme/app_colors.dart';
import '../../l10n/app_localizations.dart';
import '../../src/rust/api/types.dart';

/// "44.1" for 44 100 Hz, "48" for 48 000 Hz.
String formatKhz(int hz) {
  final khz = hz / 1000;
  return khz == khz.roundToDouble()
      ? khz.toStringAsFixed(0)
      : khz.toStringAsFixed(1);
}

/// "3:07", or "1:02:03" past an hour.
String formatTime(Duration d) {
  final s = d.inSeconds;
  final mm = (s ~/ 60 % 60).toString().padLeft(2, '0');
  final ss = (s % 60).toString().padLeft(2, '0');
  return s >= 3600 ? '${s ~/ 3600}:$mm:$ss' : '${s ~/ 60}:$ss';
}

Duration animationDuration(BuildContext context, int ms) =>
    MediaQuery.disableAnimationsOf(context)
    ? Duration.zero
    : Duration(milliseconds: ms);

/// The big play/pause button, in the brand gradient.
class PlayButton extends StatelessWidget {
  const PlayButton({
    super.key,
    required this.playing,
    required this.enabled,
    required this.onPressed,
  });

  final bool playing;
  final bool enabled;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context);
    return Semantics(
      button: true,
      label: playing ? l10n.playerPause : l10n.playerPlay,
      child: Opacity(
        opacity: enabled ? 1 : 0.4,
        child: DecoratedBox(
          decoration: const BoxDecoration(
            shape: BoxShape.circle,
            gradient: LinearGradient(
              colors: [AppColors.brandViolet, AppColors.brandCoral],
              begin: Alignment.topLeft,
              end: Alignment.bottomRight,
            ),
          ),
          child: IconButton(
            key: const Key('playPause'),
            iconSize: 40,
            padding: const EdgeInsets.all(16),
            color: Colors.white,
            tooltip: playing ? l10n.playerPause : l10n.playerPlay,
            onPressed: enabled ? onPressed : null,
            icon: AnimatedSwitcher(
              duration: animationDuration(context, 150),
              child: Icon(
                playing ? Icons.pause_rounded : Icons.play_arrow_rounded,
                key: ValueKey(playing),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Where the sound goes: device, rate, format, and the fidelity flags.
class OutputPanel extends StatelessWidget {
  const OutputPanel({super.key, required this.output});

  final OutputInfo output;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context);
    final theme = Theme.of(context);
    final format = output.sampleFormat.name.toUpperCase();
    final chips = <Widget>[
      _Flag(
        output.path == OutputPath.direct
            ? l10n.outputDirect
            : l10n.outputShared,
      ),
      if (output.bitPerfect)
        _Flag(
          l10n.outputBitPerfect,
          highlight: true,
          key: const Key('bitPerfect'),
        ),
      if (output.resampling) _Flag(l10n.outputResampled),
      if (output.dithering) _Flag(l10n.outputDithered),
    ];
    return Card(
      color: theme.colorScheme.surfaceContainerHigh,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              l10n.outputDetails(
                output.deviceName,
                formatKhz(output.sampleRate),
                format,
              ),
              style: theme.textTheme.bodyMedium,
            ),
            const SizedBox(height: 8),
            Wrap(spacing: 8, runSpacing: 8, children: chips),
          ],
        ),
      ),
    );
  }
}

class _Flag extends StatelessWidget {
  const _Flag(this.label, {super.key, this.highlight = false});

  final String label;
  final bool highlight;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Chip(
      label: Text(label),
      visualDensity: VisualDensity.compact,
      backgroundColor: highlight ? AppColors.brandVioletDeep : scheme.surface,
      labelStyle: TextStyle(
        color: highlight ? Colors.white : scheme.onSurface,
        fontWeight: highlight ? FontWeight.w600 : FontWeight.normal,
      ),
    );
  }
}
