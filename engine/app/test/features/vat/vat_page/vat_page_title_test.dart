// The title bar of «ПДВ» on a phone. Its three buttons would take two lines, so
// «Імпорт вхідних ПН і РК (XML)» stays a button and the registers of issued and
// received invoices are in «⋮» of the page frame (`ActionFold`). The desktop
// keeps the three buttons.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../support/app_fonts.dart';
import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import 'vat_page_harness.dart';
import 'vat_page_test.dart' show vatRpc;

void main() {
  setUpAll(loadAppFonts);

  for (final (name, window) in [
    ('a phone', WindowSize.phone),
    ('a phone held landscape', WindowSize.phoneLandscape),
  ]) {
    testWidgets('$name: the import and «⋮» with the registers in one line', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        vatRpc(),
        location: '/vat',
        window: window,
      );
      final vat = app.harness(VatPageHarness.kind);
      final bar = vat.titleActions;
      expect(bar.actionIds, ['importIncoming']);
      expect(bar.menus, 1);
      expect(vat.page.actionLines, 1);
      final menu = await vat.titleMore.touchOpen();
      expect(menu.ids, ['registerOut', 'registerIn']);
      expect(menu.labelOf('registerOut'), 'Реєстр виданих ПН');
      await menu.touchEntry('registerIn');
      expect(app.location, contains('vat.register_in'));
    });
  }

  for (final (name, window) in [
    ('a tablet', WindowSize.tablet),
    ('the desktop', const Size(1280, 700)),
  ]) {
    testWidgets('$name: three buttons, no «⋮»', (tester) async {
      final app = await pumpApp(
        tester,
        vatRpc(),
        location: '/vat',
        window: window,
      );
      final vat = app.harness(VatPageHarness.kind);
      expect(vat.titleActions.actionIds, [
        'importIncoming',
        'registerOut',
        'registerIn',
      ]);
      expect(vat.titleActions.menus, 0);
      expect(vat.page.actionLabels, [
        'Імпорт вхідних ПН і РК (XML)',
        'Реєстр виданих ПН',
        'Реєстр отриманих ПН',
      ]);
    });
  }
}
