// Checks that each service screen opens on a phone (portrait and landscape) and
// a tablet without an overflow, its own or that of the surrounding shell.
import 'package:flutter_test/flutter_test.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import '../settings/settings_fixtures.dart';

void main() {
  // The user list and the audit journal are not listed here: their own tests
  // (users_page_test, audit_journal_page_test) have the data for them.
  final screens = <String, FakeRpc Function()>{
    for (final location in const [
      '/',
      '/admin/base',
      '/settings',
      '/settings?tab=accounting',
      '/settings?tab=norms',
      '/settings?tab=rates',
      '/settings?tab=network',
      '/settings?tab=interface',
      '/settings?tab=bugReports',
      '/section/sales',
      '/section/admin',
    ])
      location: standardRpc,
    '/settings?tab=program': programSettingsRpc,
  };
  for (final window in [
    WindowSize.phone,
    WindowSize.phoneLandscape,
    WindowSize.tablet,
  ]) {
    for (final MapEntry(key: location, value: rpc) in screens.entries) {
      testWidgets('$location on ${window.width.toInt()}×'
          '${window.height.toInt()}', (tester) async {
        final app = await pumpApp(
          tester,
          rpc(),
          location: location,
          window: window,
        );
        expect(app.location, location);
      });
    }
  }
}
