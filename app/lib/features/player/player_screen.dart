import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../../src/rust/api/types.dart';
import 'engine_error_text.dart';
import 'player_controller.dart';
import 'player_state.dart';
import 'player_widgets.dart';

const _audioExtensions = [
  'flac',
  'mp3',
  'm4a',
  'aac',
  'alac',
  'wav',
  'aif',
  'aiff',
  'ogg',
  'oga',
];

/// Phase 1 player: pick files, play them, see where the sound goes.
class PlayerScreen extends ConsumerWidget {
  const PlayerScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l10n = AppLocalizations.of(context);
    final state = ref.watch(playerProvider);
    final controller = ref.read(playerProvider.notifier);
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 560),
            child: ListView(
              padding: const EdgeInsets.all(24),
              children: [
                Align(
                  alignment: Alignment.centerLeft,
                  child: FilledButton.tonalIcon(
                    key: const Key('openFiles'),
                    icon: const Icon(Icons.library_music_rounded),
                    label: Text(l10n.playerOpenFiles),
                    onPressed: () => _pickFiles(context, controller),
                  ),
                ),
                const SizedBox(height: 24),
                if (state.lastError case final kind?)
                  _ErrorBanner(
                    text: engineErrorText(l10n, kind),
                    onDismiss: controller.dismissError,
                  ),
                if (state.queue.isEmpty)
                  Text(l10n.playerEmpty, textAlign: TextAlign.center)
                else
                  _NowPlaying(state: state),
                const SizedBox(height: 24),
                _Transport(state: state, controller: controller),
                const SizedBox(height: 16),
                _Volume(volume: state.volume, onChanged: controller.setVolume),
                if (state.output case final output?) ...[
                  const SizedBox(height: 16),
                  OutputPanel(output: output),
                ],
                const SizedBox(height: 32),
                Text(
                  l10n.engineVersion(ref.watch(engineVersionProvider)),
                  key: const Key('engineVersion'),
                  textAlign: TextAlign.center,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Future<void> _pickFiles(BuildContext context, PlayerController c) async {
    final l10n = AppLocalizations.of(context);
    final files = await openFiles(
      acceptedTypeGroups: [
        XTypeGroup(label: l10n.playerAudioFiles, extensions: _audioExtensions),
      ],
    );
    await c.openFiles([for (final f in files) f.path]);
  }
}

class _NowPlaying extends StatelessWidget {
  const _NowPlaying({required this.state});

  final PlayerViewState state;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context);
    final theme = Theme.of(context);
    final track = state.track;
    final index = state.index;
    final title = track == null ? l10n.playerLoading : _fileTitle(track.path);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          title,
          key: const Key('trackTitle'),
          style: theme.textTheme.headlineSmall,
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
        ),
        if (index != null)
          Text(l10n.playerTrackOf(index + 1, state.queue.length)),
        if (track != null)
          Text(
            l10n.trackDetails(
              track.codec.toUpperCase(),
              formatKhz(track.sampleRate),
              track.bitsPerSample == null
                  ? l10n.trackLossy
                  : l10n.trackBits(track.bitsPerSample!),
            ),
            style: theme.textTheme.bodySmall,
          ),
      ],
    );
  }

  static String _fileTitle(String path) {
    final name = path.split(RegExp(r'[/\\]')).last;
    final dot = name.lastIndexOf('.');
    return dot > 0 ? name.substring(0, dot) : name;
  }
}

class _Transport extends StatelessWidget {
  const _Transport({required this.state, required this.controller});

  final PlayerViewState state;
  final PlayerController controller;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context);
    final hasQueue = state.queue.isNotEmpty;
    final duration = state.duration;
    final maxMs = (duration?.inMilliseconds ?? 0).toDouble();
    final posMs = state.position.inMilliseconds.toDouble().clamp(0.0, maxMs);
    return Column(
      children: [
        Slider(
          key: const Key('position'),
          padding: EdgeInsets.zero,
          value: maxMs > 0 ? posMs : 0,
          max: maxMs > 0 ? maxMs : 1,
          onChanged: maxMs > 0 && hasQueue
              ? (ms) => controller.seek(Duration(milliseconds: ms.round()))
              : null,
        ),
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            Text(formatTime(state.position)),
            Text(duration == null ? '' : formatTime(duration)),
          ],
        ),
        const SizedBox(height: 8),
        Row(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            IconButton(
              iconSize: 32,
              tooltip: l10n.playerPrevious,
              onPressed: hasQueue ? controller.previous : null,
              icon: const Icon(Icons.skip_previous_rounded),
            ),
            const SizedBox(width: 16),
            PlayButton(
              playing: state.isPlaying,
              enabled: hasQueue && state.playback != PlaybackState.idle,
              onPressed: controller.togglePlay,
            ),
            const SizedBox(width: 16),
            IconButton(
              iconSize: 32,
              tooltip: l10n.playerNext,
              onPressed: hasQueue ? controller.next : null,
              icon: const Icon(Icons.skip_next_rounded),
            ),
          ],
        ),
      ],
    );
  }
}

class _Volume extends StatelessWidget {
  const _Volume({required this.volume, required this.onChanged});

  final double volume;
  final ValueChanged<double> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context);
    return Row(
      children: [
        Icon(
          volume == 0 ? Icons.volume_off_rounded : Icons.volume_up_rounded,
          semanticLabel: l10n.playerVolume,
        ),
        Expanded(
          child: Slider(
            key: const Key('volume'),
            value: volume,
            label: l10n.playerVolume,
            onChanged: onChanged,
          ),
        ),
      ],
    );
  }
}

class _ErrorBanner extends StatelessWidget {
  const _ErrorBanner({required this.text, required this.onDismiss});

  final String text;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context);
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 16),
      child: Material(
        color: scheme.errorContainer,
        borderRadius: BorderRadius.circular(12),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 8, 8, 8),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  text,
                  key: const Key('errorText'),
                  style: TextStyle(color: scheme.onErrorContainer),
                ),
              ),
              TextButton(
                onPressed: onDismiss,
                style: TextButton.styleFrom(
                  foregroundColor: scheme.onErrorContainer,
                ),
                child: Text(l10n.errorDismiss),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
