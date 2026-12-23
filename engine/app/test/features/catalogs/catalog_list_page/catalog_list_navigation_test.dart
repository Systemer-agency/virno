// Tests leaving a card opened from a list by navigation (the menu, Ctrl+K, an
// address) instead of «Закрити»: the list it came from is shown again and its
// commands work, and «Відкрити» does not stay busy waiting for a card that is
// gone («Створити (Ins)» and the whole panel must not stay disabled with a
// spinner until F5).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets(
    'a card left by going to its list by the menu: the list is not busy, Ins opens a new card',
    (tester) async {
      final rpc = standardRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/counterparty',
      );
      final list = app.catalogList;
      await list.open('ТОВ «Альфа»');
      expect(app.location, startsWith('/catalogs/counterparty/'));

      app.router.go('/catalogs/counterparty');
      // Not pumpAndSettle: a busy button spins for ever.
      for (var i = 0; i < 5; i++) {
        await tester.pump(const Duration(milliseconds: 200));
      }
      expect(app.location, '/catalogs/counterparty');
      expect(list.createButton.isEnabled, isTrue);

      await list.table.focus();
      await list.keys.press(LogicalKeyboardKey.insert);
      expect(app.location, startsWith('/catalogs/counterparty/new'));
    },
  );
}
