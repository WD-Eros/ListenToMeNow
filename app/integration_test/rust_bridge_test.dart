import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:listen_to_me_now/app.dart';
import 'package:listen_to_me_now/src/rust/api/engine.dart';
import 'package:listen_to_me_now/src/rust/frb_generated.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  test('engine_version comes from the Rust crate manifest', () {
    final version = engineVersion();
    expect(version, matches(RegExp(r'^\d+\.\d+\.\d+$')));
    // On desktop, cross-check against native/Cargo.toml.
    final manifest = File('../native/Cargo.toml');
    if (manifest.existsSync()) {
      expect(manifest.readAsStringSync(), contains('version = "$version"'));
    }
  });

  testWidgets('home screen shows the engine version from Rust', (tester) async {
    await tester.pumpWidget(const ProviderScope(child: ListenToMeNowApp()));
    await tester.pumpAndSettle();
    expect(find.textContaining(engineVersion()), findsOneWidget);
  });
}
