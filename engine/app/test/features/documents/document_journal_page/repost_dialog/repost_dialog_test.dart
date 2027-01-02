// «Перепровести документи за період» of the journal (`RepostDialog`):
// `doc.repost` for the journal range, the summary, the errors that open
// their documents, and the check of the range before any call.
import 'package:flutter_test/flutter_test.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import 'repost_dialog_harness.dart';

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
  ..onValue('doc.get', invoiceJson(status: 'POSTED'));

/// The journal, then «Перепровести за період…».
Future<(TestApp, RepostDialogHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  final app = await pumpApp(tester, rpc, location: '/documents');
  final dialog = await app.journal.openRepost();
  return (app, dialog);
}

void main() {
  testWidgets(
    'group reposting: doc.repost for the journal range, errors link to documents',
    (tester) async {
      final rpc = _rpc()
        ..onValue('doc.repost', {
          'reposted': 3,
          'errors': [
            {
              'id': invoiceId,
              'message': 'Недостатньо залишку: Стілець офісний, є 1,000',
            },
          ],
        });
      final (app, dialog) = await _open(tester, rpc);
      expect(dialog, isShown);
      await dialog.run();
      expect(rpc.lastParams('doc.repost'), {
        'org': orgId,
        'from': '2026-03-01',
        'to': '2026-03-31',
      });
      expect(dialog.summary, 'Перепроведено документів: 3, з помилками: 1');
      expect(
        app.screen,
        showsText('Перепроведено документів: 3, з помилками: 1'),
      );
      final error = dialog.error(invoiceId);
      expect(
        error,
        showsText('Реалізація товарів і послуг РН-000012 від 15.03.2026'),
      );
      expect(
        app.screen,
        showsText('Реалізація товарів і послуг РН-000012 від 15.03.2026'),
      );
      expect(error, showsText('Недостатньо залишку: Стілець офісний, є 1,000'));
      expect(
        app.screen,
        showsText('Недостатньо залишку: Стілець офісний, є 1,000'),
      );
      await error.tap();
      expect(app.location, '/documents/$invoiceId');
    },
  );

  testWidgets('group reposting rejects an inverted range without a call', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('doc.repost', {'reposted': 0, 'errors': <Object?>[]});
    final (app, dialog) = await _open(tester, rpc);
    await dialog.from.commitText('01.04.2026');
    await dialog.run();
    expect(rpc.count('doc.repost'), 0);
    expect(app.screen, showsText('Початок періоду пізніший за кінець'));
  });

  testWidgets('Ctrl+Enter reposts; a field error stands under the field', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('doc.repost', {'reposted': 2, 'errors': <Object?>[]});
    final (app, dialog) = await _open(tester, rpc);
    expect(dialog.runButton.label, 'Перепровести');
    expect(dialog.runButton.tooltip, contains('(Ctrl+Enter)'));
    // Right after opening: the focus is in «З», the key works.
    expect(dialog.from.hasFocus, isTrue);
    await dialog.keys.submit();
    expect(rpc.count('doc.repost'), 1);
    expect(dialog.summary, 'Перепроведено документів: 2');
    expect(dialog.runButton.label, 'Перепровести ще раз');
    expect(dialog.runButton.tooltip, contains('(Ctrl+Enter)'));

    await dialog.from.commitText('01.04.2026');
    await dialog.keys.submit();
    expect(rpc.count('doc.repost'), 1);
    // «З» and «По» are one field «Період»: the message is under its frame
    expect(dialog.period.errorText, 'Початок періоду пізніший за кінець');
  });
}
