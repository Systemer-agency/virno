// Checks the «Потребує уваги» block of a section's workplace.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_workspace.dart';
import '../../../../support/test_app.dart';
import '../section_page_harness.dart';

void main() {
  testWidgets('the tone follows the urgency, the sentence says it in words; '
      'a tile opens what it counts: the journal of the section with the '
      'drafts of the period, of the types that are posted, without those '
      'marked for deletion — the documents it counted', (tester) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    // An invoice to a customer is not posted (as in ledgerd).
    final types = rpc.handlerOf('meta.documentTypes')!;
    rpc.on('meta.documentTypes', (p) async {
      return [
        for (final t in asJsonList(await types(p), 't').map(asJsonMap))
          t['code'] == 'trade.customer_invoice' ? {...t, 'postable': false} : t,
      ];
    });
    fakeWorkspace(rpc);
    fakeSignals(rpc, {
      'engine.unposted_documents': signalView(
        'engine.unposted_documents',
        2,
        text: 'Реалізації товарів і послуг — 2',
        target: {
          'kind': 'DOCUMENT_JOURNAL',
          'section': 'sales',
          'status': 'DRAFT',
          'from': '2026-03-01',
          'to': '2026-03-31',
          'postable': true,
          'includeDeleted': false,
        },
      ),
      'vat.registration_deadlines': signalView(
        'vat.registration_deadlines',
        1,
        text: 'строк реєстрації — до 15.04.2026',
        severity: 'WARNING',
      ),
    });
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final block = app.harness(SectionPageHarness.kind).attention;
    expect(block.labels, ['Непроведені документи', 'ПН не зареєстровано']);
    final vat = block.tile('vat.registration_deadlines');
    expect(vat.tone, StatusTone.warning);
    expect(vat.sentence, 'строк реєстрації — до 15.04.2026');
    // No target: the tile does not lead anywhere.
    await vat.click();
    expect(app.location, '/section/sales');

    await block.tile('engine.unposted_documents').click();
    expect(
      app.location,
      '/documents?section=sales&status=draft&from=2026-03-01&to=2026-03-31'
      '&postable=true&includeDeleted=false',
    );
    expect(app.journal.title, 'Документи розділу «Продаж»');
    // The filter names its types: the ones that are posted.
    expect(app.journal.texts, contains('Усі види, що проводяться'));
    expect(
      app.journal.page.subtitle,
      'Документів: 0, без позначених на вилучення',
    );
    final asked = rpc.lastParams('doc.list');
    expect(asked['types'], contains('trade.sales_invoice'));
    expect(asked['types'], isNot(contains('trade.customer_invoice')));
    expect(asked['types'], isNot(contains('cash.bank_receipt')));
    expect(asked['status'], 'DRAFT');
    expect(asked['includeDeleted'], false);
  });

  group('the light numbers first, then the heavy ones', () {
    /// «Продаж»: two light signals with numbers and two heavy ones
    /// (`trade.customer_debts`, `trade.fx_terms` of the menu). If [heavy] is
    /// given, the heavy call waits for it.
    FakeRpc rpc({
      Completer<void>? heavy,
      bool heavyFails = false,
      Completer<void> Function()? light,
    }) {
      final rpc = standardRpc()..on('doc.list', (p) => page(const []));
      fakeWorkspace(rpc);
      fakeSignals(rpc, {
        'engine.unposted_documents': signalView('engine.unposted_documents', 3),
        'trade.unpaid_invoices': signalView('trade.unpaid_invoices', 7),
        'trade.customer_debts': signalView(
          'trade.customer_debts',
          4,
          severity: 'WARNING',
          cost: 'HEAVY',
        ),
        'trade.fx_terms': signalView('trade.fx_terms', 0, cost: 'HEAVY'),
      });
      final counted = rpc.handlerOf('review.signal.list')!;
      rpc.on('review.signal.list', (p) async {
        if (p['signals'] != null) {
          await heavy?.future;
          if (heavyFails) {
            throw const RpcException(
              code: RpcErrorCode.internalError,
              message: 'збій',
            );
          }
        } else {
          await light?.call().future;
        }
        return counted(p);
      });
      return rpc;
    }

    testWidgets('the light tiles have their numbers while the heavy ones are '
        'counted; those are named in the line under the tiles and come by '
        'one call of the heavy signals', (tester) async {
      final heavy = Completer<void>();
      final server = rpc(heavy: heavy);
      final app = await pumpApp(tester, server, location: '/section/sales');
      final block = app.harness(SectionPageHarness.kind).attention;
      // The first call: the light ones only.
      expect(server.paramsOf('review.signal.list').first['cost'], 'LIGHT');
      expect(block.tile('engine.unposted_documents').number, '3');
      expect(block.tile('trade.unpaid_invoices').number, '7');
      // No empty tile for a number on its way: it may go with a zero.
      expect(block.tiles, hasLength(2));
      expect(
        block.zeroLine.text,
        endsWith(
          'Рахується: «Борги покупців понад 30 днів», «Строки розрахунків '
          'за експортом»',
        ),
      );
      // The second call requests all the heavy signals together, by their
      // codes.
      final second = server.lastParams('review.signal.list');
      expect(second['signals'], ['trade.customer_debts', 'trade.fx_terms']);
      expect(second['cost'], isNull);
      expect(server.count('review.signal.list'), 2);
      heavy.complete();
      await app.screen.settle();
      expect(block.tile('trade.customer_debts').number, '4');
      expect(block.tile('trade.customer_debts').tone, StatusTone.warning);
      // A heavy signal that counts to zero goes under the tiles, like a light
      // one.
      expect(block.labels, isNot(contains('Строки розрахунків за експортом')));
      expect(block.zeroLine.text, contains('Строки розрахунків за експортом'));
      expect(block.zeroLine.text, isNot(contains('Рахується')));
      expect(block.tile('trade.unpaid_invoices').number, '7');
    });

    testWidgets('a document written while the heavy ones are counted: the '
        'heavy numbers that came meanwhile stay when the light ones come '
        'again', (tester) async {
      final heavy = Completer<void>();
      // The light calls respond immediately until a document is written; then
      // the light call waits for [gate].
      var gate = Completer<void>()..complete();
      final server = rpc(heavy: heavy, light: () => gate);
      final app = await pumpApp(tester, server, location: '/section/sales');
      final block = app.harness(SectionPageHarness.kind).attention;
      expect(block.tile('trade.customer_debts'), isNotShown);
      gate = Completer<void>();
      final before = server.count('review.signal.list');
      app.feed.push({'entity': 'DOCUMENT', 'id': 'd1', 'action': 'SAVED'});
      await tester.pump(const Duration(milliseconds: 1500));
      // The light signals are requested again and wait; the heavy ones arrive.
      expect(server.count('review.signal.list'), before + 1);
      expect(server.lastParams('review.signal.list')['cost'], 'LIGHT');
      heavy.complete();
      await tester.pump();
      await tester.pump();
      expect(block.tile('trade.customer_debts').number, '4');
      gate.complete();
      await app.screen.settle();
      expect(block.tile('trade.customer_debts').number, '4');
      expect(block.tile('trade.unpaid_invoices').number, '7');
    });

    testWidgets('Ctrl+Shift+F5: a heavy number stays on its tile while it is '
        'counted again', (tester) async {
      var heavy = Completer<void>()..complete();
      final server = rpc();
      final counted = server.handlerOf('review.signal.list')!;
      server.on('review.signal.list', (p) async {
        if (p['signals'] != null) await heavy.future;
        return counted(p);
      });
      final app = await pumpApp(tester, server, location: '/section/sales');
      final block = app.harness(SectionPageHarness.kind).attention;
      expect(block.tile('trade.customer_debts').number, '4');
      heavy = Completer<void>();
      await block.tile('trade.unpaid_invoices').focus();
      await app.screen.keys.refresh();
      expect(server.lastParams('review.signal.list')['signals'], [
        'trade.customer_debts',
        'trade.fx_terms',
      ]);
      expect(block.tile('trade.customer_debts').number, '4');
      // A heavy zero stays in the line under the tiles: no «0» tile appears and
      // disappears while it is counted.
      expect(block.labels, isNot(contains('Строки розрахунків за експортом')));
      expect(block.zeroLine.text, contains('Строки розрахунків за експортом'));
      heavy.complete();
      await app.screen.settle();
      expect(block.tile('trade.customer_debts').number, '4');
      expect(block.labels, isNot(contains('Строки розрахунків за експортом')));
    });

    testWidgets('the heavy call failed: each heavy tile says so with '
        '«Повторити», the light numbers stay', (tester) async {
      final server = rpc(heavyFails: true);
      final app = await pumpApp(tester, server, location: '/section/sales');
      final block = app.harness(SectionPageHarness.kind).attention;
      expect(block.tile('trade.unpaid_invoices').number, '7');
      final debts = block.tile('trade.customer_debts');
      expect(debts.state, SignalTileState.failed);
      expect(block.tile('trade.fx_terms').state, SignalTileState.failed);
      // «Повторити» requests only that tile.
      fakeSignals(server, {
        'trade.customer_debts': signalView(
          'trade.customer_debts',
          4,
          cost: 'HEAVY',
        ),
      });
      await debts.retryButton.tap();
      expect(server.lastParams('review.signal.list')['signals'], [
        'trade.customer_debts',
      ]);
      expect(block.tile('trade.customer_debts').number, '4');
      expect(block.tile('trade.fx_terms').state, SignalTileState.failed);
      expect(block.tile('engine.unposted_documents').number, '3');
    });
  });
}
