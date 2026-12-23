// Checks the «Усе в розділі» index of a section's workplace.
import 'package:flutter_test/flutter_test.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import '../section_page_harness.dart';

void main() {
  testWidgets('↑ ↓ go through the entries of every group in a row; the index '
      'is one stop of Tab; Enter opens; «+» creates', (tester) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final index = app.harness(SectionPageHarness.kind).index;
    await index.item('document', 'trade.debt_offset').focus();
    await app.screen.keys.arrowDown();
    expect(index.focusedItem, 'section-item-catalog-counterparty');
    await app.screen.keys.arrowUp();
    expect(index.focusedItem, 'section-item-document-trade.debt_offset');
    await app.screen.keys.arrowDown();
    await app.screen.keys.tab();
    // Off the index: Tab stops at it once.
    expect(index.focusedItem, isNull);
    await app.screen.keys.shiftTab();
    expect(index.focusedItem, 'section-item-catalog-counterparty');
    await app.screen.keys.enter();
    expect(app.location, '/catalogs/counterparty');
    app.router.pop();
    await app.screen.settle();
    await index.create('trade.customer_invoice').tap();
    expect(app.location, '/documents/new/trade.customer_invoice');
  });
}
