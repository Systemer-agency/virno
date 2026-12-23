// Tests reaching the tabs of the table parts from the keyboard: Tab from the
// last field of the header comes to the tab strip before the row buttons;
// Alt+PgDn / Alt+PgUp switch the tabs, because Chrome and Edge keep Ctrl+PgDn /
// Ctrl+PgUp for their own tabs (which would leave «Послуги» of a sale
// unreachable from the keyboard in Chrome).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets(
    'Tab from the header reaches the tab strip before «+»; Alt+PgDn shows «Послуги», Ins adds its row',
    (tester) async {
      final rpc = standardRpc()..onValue('doc.get', invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.field('counterparty').focus();
      var strip = false;
      for (var i = 0; i < 20; i++) {
        await form.keys.tab();
        if (form.tableTabs.hasFocus) {
          strip = true;
          break;
        }
        expect(
          form.addRowButton.hasFocus,
          isFalse,
          reason: '«+» before the tabs',
        );
      }
      expect(strip, isTrue);
      expect(form.tableTabs.selectedLabel, startsWith('Товари'));

      await form.keys.alt(LogicalKeyboardKey.pageDown);
      expect(form.tableTabs.selectedLabel, startsWith('Послуги'));
      await form.keys.insertRow();
      expect(form.tableTab('services').text, 'Послуги (1)');
      // From the grid of the tab, Alt+PgUp goes back.
      expect(form.table('services').hasFocus, isTrue);
      await form.keys.alt(LogicalKeyboardKey.pageUp);
      expect(form.tableTabs.selectedLabel, startsWith('Товари'));
    },
  );

  testWidgets(
    'Alt+PgDn from the grid takes the keyboard into the grid of the tab shown; Alt+PgUp from there goes back',
    (tester) async {
      final rpc = standardRpc()..onValue('doc.get', invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.table('goods').focus();
      expect(form.table('goods').hasFocus, isTrue);

      await form.keys.alt(LogicalKeyboardKey.pageDown);
      expect(form.tableTabs.selectedLabel, startsWith('Послуги'));
      expect(form.table('services').hasFocus, isTrue);
      await form.keys.alt(LogicalKeyboardKey.pageUp);
      expect(form.tableTabs.selectedLabel, startsWith('Товари'));
      expect(form.table('goods').hasFocus, isTrue);
    },
  );
}
