// Checks the «Створити» block of a section's workplace.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_workspace.dart';
import '../../../../support/test_app.dart';
import '../section_page_harness.dart';

void main() {
  testWidgets('«Банк і каса»: three cards share the row; a processor card '
      'opens its screen, a document card a new document', (tester) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    fakeWorkspace(rpc);
    fakeSignals(rpc, const {});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/section/cash',
      window: const Size(2560, 1000),
    );
    final actions = app.harness(SectionPageHarness.kind).actions;
    expect(actions.labels, [
      'Імпорт банківської виписки',
      'Надходження на банківський рахунок',
      'Списання з банківського рахунку',
    ]);
    expect(actions.firstRowCount, 3);
    expect(actions.card('cash.import').shownKey, '1');
    await actions.card('cash.bank_payment').click();
    expect(app.location, '/documents/new/cash.bank_payment');
    app.router.pop();
    await app.screen.settle();
    await app.screen.keys.pressCharacter(LogicalKeyboardKey.digit1, '1');
    expect(app.location, '/bank');
  });

  testWidgets('the arrows move over the grid in both directions: ↓ ↑ by '
      'the column, ← → by the cell, Home and End; ↑ from the first row '
      'stays', (tester) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    fakeWorkspace(rpc);
    fakeSignals(rpc, const {});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/section/sales',
      window: const Size(1440, 900),
    );
    final page0 = app.harness(SectionPageHarness.kind);
    final actions = page0.actions;
    final labels = actions.labels;
    // Two rows: the five actions do not fit in one row at this width (the test
    // font is wide).
    expect(actions.rowCount, 2);
    final columns = actions.firstRowCount;
    expect(columns, inInclusiveRange(2, 4));
    await actions.card('trade.sales_invoice').focus();
    await app.screen.keys.arrowRight();
    expect(actions.focusedLabel, labels[1]);
    await app.screen.keys.arrowLeft();
    expect(actions.focusedLabel, labels[0]);
    await app.screen.keys.arrowDown();
    expect(actions.focusedLabel, labels[columns]);
    await app.screen.keys.arrowUp();
    expect(actions.focusedLabel, labels[0]);
    // → from the end of the first row: the first cell of the second
    for (var i = 1; i < columns; i++) {
      await app.screen.keys.arrowRight();
    }
    await app.screen.keys.arrowRight();
    expect(actions.focusedLabel, labels[columns]);
    await app.screen.keys.end();
    expect(actions.focusedLabel, 'Коригування реалізації');
    await app.screen.keys.arrowRight();
    expect(actions.focusedLabel, 'Коригування реалізації');
    await app.screen.keys.home();
    expect(actions.focusedLabel, 'Реалізація товарів і послуг');
    await app.screen.keys.arrowUp();
    expect(actions.focusedLabel, 'Реалізація товарів і послуг');
  });

  testWidgets('a grid at any width: cells of one width under the title, at '
      'most two rows, every name whole; what does not fit is behind «Ще N» '
      'in the last cell, a menu with the same keys; the keys 1…5 work for '
      'it too', (tester) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    fakeWorkspace(rpc);
    fakeSignals(rpc, const {});
    for (final width in const [900.0, 1024.0, 1280.0, 1440.0, 1920.0, 2560.0]) {
      for (final section in const ['sales', 'cash']) {
        final app = await pumpApp(
          tester,
          rpc,
          location: '/section/$section',
          window: Size(width, 900),
        );
        final actions = app.harness(SectionPageHarness.kind).actions;
        final at = '$section $width';
        expect(actions.isCells, isTrue, reason: at);
        expect(
          actions.rowCount,
          lessThanOrEqualTo(DsWorkspace.actionRows),
          reason: at,
        );
        expect(actions.cellWidths, hasLength(1), reason: at);
        expect(
          actions.cellWidths.single,
          greaterThanOrEqualTo(DsWorkspace.actionTileMinWidth),
          reason: at,
        );
        // compact: squarer than a button of a toolbar, not a card; a third
        // line of the names only where it keeps every cell in one row
        for (final h in actions.cellHeights) {
          expect(
            h,
            inInclusiveRange(
              DsWorkspace.actionHeight,
              actions.rowCount == 1 ? 72 : DsWorkspace.actionHeight,
            ),
            reason: at,
          );
        }
        expect(
          actions.title.rect.bottom,
          lessThanOrEqualTo(actions.cards.first.rect.top),
          reason: at,
        );
        for (final c in actions.cards) {
          expect(c.isNameCut, isFalse, reason: '$at ${c.label}');
        }
        expect(actions.namesCutAcross, isEmpty, reason: at);
        final rest = actions.labels.length - actions.shownLabels.length;
        expect(actions.moreLabel, rest == 0 ? isNull : 'Ще $rest', reason: at);
      }
    }
    final app = await pumpApp(
      tester,
      rpc,
      location: '/section/sales',
      window: const Size(900, 768),
    );
    final actions = app.harness(SectionPageHarness.kind).actions;
    expect(actions.moreLabel, isNotNull);
    final menu = await actions.openMore();
    expect(menu.labels.last, 'Коригування реалізації 5');
    await app.screen.keys.press(LogicalKeyboardKey.escape);
    // The fifth action is behind «Ще», its key still works.
    await app.screen.keys.pressCharacter(LogicalKeyboardKey.digit5, '5');
    expect(app.location, '/documents/new/trade.sales_adjustment');
  });
}
