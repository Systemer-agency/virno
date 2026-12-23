// Checks the search of a section: what is in the section and its documents.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/typed_ahead.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_workspace.dart';
import '../../../../support/test_app.dart';
import '../section_page_harness.dart';

/// Simulates keys as they come on the web: when a field has just got the
/// keyboard, a key arrives without its text and the page types it
/// (`keepTypedKey`), so no letter is lost.
void _asTheWeb() {
  refKeepsTypedKeys = true;
  addTearDown(() => refKeepsTypedKeys = kIsWeb);
  final hasFocus = browserTextFieldHasFocus;
  browserTextFieldHasFocus = () => false;
  addTearDown(() => browserTextFieldHasFocus = hasFocus);
}

void main() {
  testWidgets('«У розділі» — the actions and the entries of the index, the '
      'best first; «Документи» — up to five by number or counterparty, '
      'after a pause', (tester) async {
    final rpc = standardRpc()
      ..on('doc.list', (p) {
        if (p['search'] == null) return page(const []);
        return page([
          {
            'id': '0192f000-0000-7000-8000-0000000000d1',
            'type': 'trade.sales_invoice',
            'typeLabel': 'Реалізація товарів і послуг',
            'number': 'РН-000042',
            'date': '2026-03-18',
            'status': 'POSTED',
            'total': '24000.00',
            r'counterparty$': 'ТОВ «Альфа»',
          },
        ]);
      });
    fakeWorkspace(rpc);
    fakeSignals(rpc, const {});
    _asTheWeb();
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final page0 = app.harness(SectionPageHarness.kind);
    await app.screen.keys.typeKeys('акт');
    expect(page0.search.query, 'акт');
    final results = page0.results;
    expect(results.hits.first, startsWith('Акт звірки взаєморозрахунків'));
    // The results float over the page, so the blocks stay where they were.
    expect(page0.actions.labels, hasLength(5));
    await tester.pump(DsDuration.searchDebounce * 2);
    await app.screen.settle();
    final asked = rpc.lastParams('doc.list');
    expect(asked['search'], 'акт');
    expect(asked['limit'], 5);
    expect(asked['includeDeleted'], false);
    expect(results.documents.single, contains('РН-000042'));

    // ↓ moves into the results, and Enter opens one.
    await app.screen.keys.arrowDown();
    expect(results.focused, 0);
    await app.screen.keys.enter();
    expect(app.location, startsWith('/reports/trade.reconciliation_act'));
  });

  testWidgets('Enter in the field opens the first result', (tester) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    fakeWorkspace(rpc);
    fakeSignals(rpc, const {});
    _asTheWeb();
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final page0 = app.harness(SectionPageHarness.kind);
    await app.screen.keys.typeKeys('рахунок');
    expect(page0.results.hits.first, startsWith('Рахунок покупцю'));
    await app.screen.keys.enterAsTheBrowser();
    expect(app.location, '/documents/new/trade.customer_invoice');
  });

  // The results layer appears one frame after the results (it is shown after
  // the frame), and ↓ typed before that frame waits for the first result
  // instead of being lost.
  testWidgets('letters and ↓ with no frame between: the keyboard goes to '
      'the first result when its layer comes', (tester) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    fakeWorkspace(rpc);
    fakeSignals(rpc, const {});
    _asTheWeb();
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final page0 = app.harness(SectionPageHarness.kind);
    await app.screen.keys.typeKeys('акт', settle: false);
    await app.screen.keys.send(LogicalKeyboardKey.arrowDown);
    await app.screen.settle();
    expect(page0.search.query, 'акт');
    expect(page0.results.hits.first, startsWith('Акт звірки'));
    expect(page0.results.focused, 0);
    await app.screen.keys.enter();
    expect(app.location, startsWith('/reports/trade.reconciliation_act'));
  });

  testWidgets('no empty node of the semantics lies over the page: the layer '
      'of the results is there only with results (QA at-drive §2.2)', (
    tester,
  ) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    fakeWorkspace(rpc);
    fakeSignals(rpc, const {});
    _asTheWeb();
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final page0 = app.harness(SectionPageHarness.kind);
    final window = tester.view.physicalSize / tester.view.devicePixelRatio;
    // A node with nothing to say that covers a quarter of the window or more:
    // one such leaf over the whole page would take every click of a script.
    List<Rect> big() => [
      for (final r in page0.emptySemanticsLeaves)
        if (r.width * r.height >= window.width * window.height / 4) r,
    ];
    expect(big(), isEmpty, reason: 'before any search');
    await app.screen.keys.typeKeys('акт');
    expect(page0.results.hits.first, startsWith('Акт звірки'));
    // Esc clears the search: the results go and so does their layer
    await app.screen.keys.escape();
    expect(page0.search.query, '');
    expect(big(), isEmpty, reason: 'after the results are gone');
  });
}
