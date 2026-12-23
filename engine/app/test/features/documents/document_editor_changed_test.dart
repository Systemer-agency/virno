// The form tells `doc.recalculate` which fields the user changed (`changed`),
// so the server clears and fills the dependent ones (choice parameters). A path
// is removed only once a response that saw it is applied.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/documents/document_editor.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';

List<String> _changedOf(JsonMap params) => [
  for (final p in asJsonList(params['changed'])) p.toString(),
];

void main() {
  late FakeRpc rpc;
  late DocumentEditor editor;

  setUp(() {
    rpc = standardRpc()..onValue('doc.get', invoiceJson());
    editor = DocumentEditor(api: LedgerApi(rpc), meta: salesInvoiceType);
  });

  tearDown(() => editor.dispose());

  test('a committed header change is sent as `changed`', () async {
    await editor.loadExisting(invoiceId);
    editor.setHeader('counterparty', betaId, repr: 'ТОВ «Бета»', commit: true);
    await pumpEventQueue();
    expect(_changedOf(rpc.lastParams('doc.recalculate')), ['counterparty']);
    expect(editor.changedPaths, isEmpty);
  });

  test('a cell change is sent with its row path', () async {
    await editor.loadExisting(invoiceId);
    editor.setCell('goods', 0, 'item', itemTableId, repr: 'Стіл письмовий');
    await pumpEventQueue();
    expect(_changedOf(rpc.lastParams('doc.recalculate')), ['goods[0].item']);
  });

  // `setDate` must tell the server about the new date, or the choice links from
  // `date` / `period` are never rechecked (`customer_return.sale` dated before
  // the return, `gph_act.contract` active on the date, the employee employed on
  // it).
  test('a changed document date is sent as `changed`', () async {
    await editor.loadExisting(invoiceId);
    rpc.on(
      'doc.recalculate',
      (p) => {
        ...recalcInvoice(asJsonMap(p['doc'])),
        'choiceNotices': [
          {
            'field': 'contract',
            'message': 'Договір очищено: не діє на дату документа',
          },
        ],
      },
    );
    final shown = <String>[];
    editor.onChoiceNotices = (n) => shown.addAll(n.map((x) => x.message));
    editor.setDate('2026-03-10', commit: true);
    await pumpEventQueue();
    final params = rpc.lastParams('doc.recalculate');
    expect(_changedOf(params), ['date']);
    expect(asJsonMap(params['doc'])['date'], '2026-03-10');
    expect(shown, ['Договір очищено: не діє на дату документа']);
    expect(editor.changedPaths, isEmpty);
  });

  test('re-entering the same date does not mark it changed', () async {
    await editor.loadExisting(invoiceId);
    editor.setDate(editor.doc!.date, commit: true);
    await pumpEventQueue();
    expect(_changedOf(rpc.lastParams('doc.recalculate')), isEmpty);
  });

  test('uncommitted edits travel with the next recalc', () async {
    await editor.loadExisting(invoiceId);
    editor.setHeader('vatMode', 'INCLUDED', commit: false);
    editor.setCell('goods', 0, 'qty', '3.000');
    await pumpEventQueue();
    expect(_changedOf(rpc.lastParams('doc.recalculate')), [
      'vatMode',
      'goods[0].qty',
    ]);
  });

  test(
    'a discarded (stale) answer keeps the paths for the next recalc',
    () async {
      await editor.loadExisting(invoiceId);
      final first = Completer<Object?>();
      var calls = 0;
      rpc.on('doc.recalculate', (p) {
        calls++;
        if (calls == 1) return first.future;
        return recalcInvoice(asJsonMap(p['doc']));
      });
      editor.setHeader('counterparty', betaId, commit: true);
      await pumpEventQueue();
      // A newer edit before the first answer arrives.
      editor.setCell('goods', 0, 'qty', '5.000');
      await pumpEventQueue();
      expect(_changedOf(rpc.paramsOf('doc.recalculate')[1]), [
        'counterparty',
        'goods[0].qty',
      ]);
      // The first response arrives late and is discarded. It drops no path that
      // only it saw, since the second response has already applied both.
      first.complete(invoiceJson());
      await pumpEventQueue();
      expect(editor.doc!.rows('goods').single['qty'], '5.000');
      expect(editor.changedPaths, isEmpty);
    },
  );

  test('a failed recalc keeps the paths', () async {
    await editor.loadExisting(invoiceId);
    rpc.onError(
      'doc.recalculate',
      const RpcException(code: RpcErrorCode.network, message: 'Немає зв’язку'),
    );
    editor.setHeader('counterparty', betaId, commit: true);
    await pumpEventQueue();
    expect(editor.changedPaths, ['counterparty']);

    rpc.on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])));
    editor.setCell('goods', 0, 'qty', '4.000');
    await pumpEventQueue();
    expect(_changedOf(rpc.lastParams('doc.recalculate')), [
      'counterparty',
      'goods[0].qty',
    ]);
    expect(editor.changedPaths, isEmpty);
  });

  test('row insert / removal drops the pending paths of that table', () async {
    await editor.loadExisting(invoiceId);
    editor.setCell('goods', 0, 'qty', '2.500', commit: false);
    editor.setHeader('vatMode', 'INCLUDED', commit: false);
    editor.addRow('goods');
    expect(editor.changedPaths, ['vatMode']);
    editor.removeRow('goods', 1);
    await pumpEventQueue();
    expect(_changedOf(rpc.lastParams('doc.recalculate')), ['vatMode']);
  });

  test('choiceNotices of an applied answer reach the form', () async {
    await editor.loadExisting(invoiceId);
    final shown = <String>[];
    editor.onChoiceNotices = (n) => shown.addAll(n.map((x) => x.message));
    rpc.on(
      'doc.recalculate',
      (p) => {
        ...recalcInvoice(asJsonMap(p['doc'])),
        'choiceNotices': [
          {
            'field': 'contract',
            'message': 'Договір очищено: укладено з іншим контрагентом',
          },
        ],
      },
    );
    editor.setHeader('counterparty', betaId, commit: true);
    await pumpEventQueue();
    expect(shown, ['Договір очищено: укладено з іншим контрагентом']);
    // The notices are not part of the document sent back.
    rpc.onValue('doc.save', invoiceJson());
    await editor.save();
    final saved = asJsonMap(rpc.lastParams('doc.save')['doc']);
    expect(saved.containsKey('choiceNotices'), isFalse);
  });

  // Saving fills a blank contract with the counterparty's «Основний договір»
  // and reports it in `choiceNotices` of the response.
  test('choiceNotices of a saved document reach the form', () async {
    await editor.loadExisting(invoiceId);
    final shown = <String>[];
    editor.onChoiceNotices = (n) => shown.addAll(n.map((x) => x.message));
    rpc.onValue('doc.save', {
      ...invoiceJson(),
      'choiceNotices': [
        {
          'field': 'contract',
          'message': 'Договір не вказано — підставлено «Основний договір з покупцем» контрагента ТОВ «Бета»',
        },
      ],
    });
    await editor.save();
    expect(shown, [
      'Договір не вказано — підставлено «Основний договір з покупцем» контрагента ТОВ «Бета»',
    ]);
  });

  test('opening another version resets the pending paths', () async {
    await editor.loadExisting(invoiceId);
    editor.setHeader('vatMode', 'INCLUDED', commit: false);
    rpc.onValue('doc.get', invoiceJson());
    await editor.reload();
    expect(editor.changedPaths, isEmpty);
  });

  test('copy passes the working date', () async {
    await editor.loadExisting(invoiceId);
    rpc.onValue('doc.copy', invoiceJson(id: null));
    await editor.copy(date: '2026-10-30');
    expect(rpc.lastParams('doc.copy'), {'id': invoiceId, 'date': '2026-10-30'});
  });

  test('GL movements keep account names and subconto ids', () {
    final g = GlMovement.fromJson({
      'lineNo': 1,
      'dr': '281',
      r'dr$': 'Товари на складі',
      'drSub': [itemChairId, null, warehouseId],
      r'drSub$': ['Стілець офісний', '', 'Основний склад'],
      'cr': '631',
      r'cr$': 'Розрахунки з вітчизняними постачальниками',
      'crSub': [alphaId],
      r'crSub$': [null],
      'amount': '300.00',
    });
    expect(g.drName, 'Товари на складі');
    expect(g.drSubIds, [itemChairId, null, warehouseId]);
    expect(g.crName, 'Розрахунки з вітчизняними постачальниками');
    expect(g.crSubIds, [alphaId]);
    // A missing name keeps its place next to the id.
    expect(g.drSub, ['Стілець офісний', '', 'Основний склад']);
    expect(g.crSub, ['']);
  });

  test('document warnings are parsed and not sent back', () {
    final d = Document.fromJson({
      ...invoiceJson(),
      'warnings': [
        {
          'field': 'contract',
          'message': 'Договір укладено з іншим контрагентом',
        },
      ],
    });
    expect(d.warnings.single.message, 'Договір укладено з іншим контрагентом');
    expect(d.toJson().containsKey('warnings'), isFalse);
  });
}
