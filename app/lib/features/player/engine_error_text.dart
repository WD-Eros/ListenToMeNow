import '../../l10n/app_localizations.dart';
import '../../src/rust/api/types.dart';

/// The user-facing text for an engine error. Engine messages are English
/// diagnostics only (ADR-0001, D8): the UI keys its text on the kind.
String engineErrorText(AppLocalizations l10n, EngineErrorKind kind) {
  return switch (kind) {
    EngineErrorKind.invalidArgument => l10n.errorInvalidArgument,
    EngineErrorKind.fileNotFound => l10n.errorFileNotFound,
    EngineErrorKind.accessDenied => l10n.errorAccessDenied,
    EngineErrorKind.unsupportedFormat => l10n.errorUnsupportedFormat,
    EngineErrorKind.decodeFailed => l10n.errorDecodeFailed,
    EngineErrorKind.unsupportedChannelLayout =>
      l10n.errorUnsupportedChannelLayout,
    EngineErrorKind.deviceUnavailable => l10n.errorDeviceUnavailable,
    EngineErrorKind.deviceBusy => l10n.errorDeviceBusy,
    EngineErrorKind.engineUnavailable => l10n.errorEngineUnavailable,
    EngineErrorKind.internal => l10n.errorInternal,
  };
}
