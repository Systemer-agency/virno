import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _draftId = '0192f000-0000-7000-8000-0000000000e3';

final _rows = [
  {
    'id': invoiceId,
    'type': 'trade.sales_invoice',
    'typeLabel': 'Реалізація товарів і послуг',
    'number': 'РН-000012',
    'date': '2026-03-15',
    'status': 'POSTED',
    'deletionMark': false,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': '',
  },
  {
    'id': _draftId,
    'type': 'cash.bank_receipt',
    'typeLabel': 'Надходження на банківський рахунок',
    'number': 'НБ-000005',
    'date': '2026-03-21',
    'status': 'DRAFT',
    'deletionMark': false,
    'total': '100.00',
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': '',
  },
];

FakeRpc _rpc() => standardRpc()
  ..on('doc.list', (p) => {'items': _rows, 'total': _rows.length})
  ..onValue('doc.markDeleted', {...invoiceJson(), 'deletionMark': true})
  ..onValue('doc.unpost', invoiceJson())
  ..onValue('doc.get', invoiceJson(status: 'POSTED'));

void main() {
  testWidgets(
    'Del on a posted document asks first; «Скасувати» sends nothing',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents');
      final journal = app.journal;
      await journal.keys.deleteRow();
      final ask = journal.deletionMarkDialog;
      expect(ask, isShown);
      expect(app.screen, showsTextContaining('РН-000012 від 15.03.2026'));
      expect(ask, showsTextContaining('РН-000012 від 15.03.2026'));
      expect(app.screen, showsTextContaining('буде скасовано'));
      expect(ask.cancelButton.label, 'Скасувати');
      await ask.cancel();
      expect(rpc.count('doc.markDeleted'), 0);

      // Confirmed: the mark is set.
      await journal.keys.deleteRow();
      expect(ask.confirmButton.label, 'Позначити на вилучення');
      await ask.confirm();
      expect(rpc.lastParams('doc.markDeleted'), {
        'id': invoiceId,
        'mark': true,
      });
      expect(app.screen, showsText('Документ позначено на вилучення'));
    },
  );

  testWidgets('Del on a draft also asks, without the unposting warning', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    final keys = app.journal.keys;
    await keys.send(LogicalKeyboardKey.arrowDown);
    await keys.deleteRow();
    expect(app.journal.deletionMarkDialog, isShown);
    expect(app.screen, hidesTextContaining('буде скасовано'));
    expect(app.screen, showsTextContaining('НБ-000005', times: null));
    await keys.escape();
    expect(rpc.count('doc.markDeleted'), 0);
  });

  // With the metadata of a real server, every type asks «Проведення документа
  // буде скасовано», but a draft has nothing posted, so the journal asks
  // according to the state of the row, as the form does.
  testWidgets('Del on a draft of a type that asks about the posting does not '
      'say the posting is cancelled', (tester) async {
    final rpc = _rpc()
      ..onValue('meta.documentTypes', documentTypesWithServerActions);
    final app = await pumpApp(tester, rpc, location: '/documents');
    final keys = app.journal.keys;
    await keys.send(LogicalKeyboardKey.arrowDown);
    await keys.deleteRow();
    final ask = app.journal.deletionMarkDialog;
    expect(ask, isShown);
    expect(ask, hidesTextContaining('скасовано'));
    expect(
      ask,
      showsTextContaining(
        'НБ-000005 від 21.03.2026 буде позначено на вилучення',
      ),
    );
    await keys.escape();

    // The posted row above it still says what is being cancelled.
    await keys.send(LogicalKeyboardKey.arrowUp);
    await keys.deleteRow();
    expect(ask, showsTextContaining('проведення буде скасовано'));
    await keys.escape();
    expect(rpc.count('doc.markDeleted'), 0);
  });

  testWidgets('«Розпровести» in the journal asks before removing movements', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    final menu = await journal.moreActions.open();
    expect(menu.labelOf('unpost'), 'Скасувати проведення');
    await menu.choose('unpost');
    final ask = journal.unpostDialog;
    expect(ask, isShown);
    expect(ask.cancelButton.label, 'Скасувати');
    await ask.cancel();
    expect(rpc.count('doc.unpost'), 0);

    await journal.unpost();
    expect(ask.confirmButton.look, ButtonLook.filled);
    expect(ask.confirmButton.label, 'Скасувати проведення');
    await ask.confirm();
    expect(rpc.lastParams('doc.unpost'), {'id': invoiceId});
  });

  testWidgets('the question of the server names the document; «Скасувати '
      'проведення» is red', (tester) async {
    const question = 'Скасувати проведення документа? Його рухи буде вилучено.';
    final rpc = _rpc()
      ..onValue('meta.documentTypes', [
        {
          ...salesInvoiceMeta,
          'actions': [
            {
              'id': 'post',
              'label': 'Провести',
              'method': 'doc.post',
              'standard': 'POST',
            },
            {
              'id': 'unpost',
              'label': 'Скасувати проведення',
              'method': 'doc.unpost',
              'standard': 'UNPOST',
              'destructive': true,
              'confirm': question,
            },
          ],
        },
        ...documentTypes.skip(1),
      ]);
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    final menu = await journal.moreActions.open();
    expect(menu.isDanger('unpost'), isTrue);
    await menu.choose('unpost');
    final ask = journal.unpostDialog;
    expect(
      ask.message,
      '$question\nДокумент: Реалізація товарів і послуг РН-000012 від '
      '15.03.2026.',
    );
    await ask.confirm();
    expect(rpc.lastParams('doc.unpost'), {'id': invoiceId});
  });
}
