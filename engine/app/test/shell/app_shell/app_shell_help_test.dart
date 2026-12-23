// F1 / «?» open the help over the current screen (`pushPage`). Every way back
// from the help («←», Esc, Alt+←, the system «назад») returns to the journal or
// the form where F1 was pressed, as it was.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../features/help/help_page/help_page_harness.dart';
import '../../harness_core/harness.dart';
import '../../support/fake_help.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

JsonMap _row(String id, String number) => {
  'id': id,
  'type': 'trade.sales_invoice',
  'typeLabel': 'Реалізація товарів і послуг',
  'number': number,
  'date': '2026-03-10',
  'status': 'DRAFT',
  'deletionMark': false,
  'total': '1.00',
  r'counterparty$': 'ТОВ «Альфа»',
  'comment': '',
};

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.list', {
    'items': [
      _row('doc-a', 'РН-000001'),
      _row('doc-b', 'РН-000002'),
      _row('doc-c', 'РН-000003'),
    ],
    'total': 3,
  })
  ..onValue('doc.get', invoiceJson())
  ..onValue('doc.movements.get', movementsJson)
  ..onValue('period.lock.get', {'org': orgId, 'lockDate': null});

/// «Продаж» describes the sales invoice under `{#doc-trade.sales_invoice}`.
FakeHelpSource _help() => FakeHelpSource({
  'sales':
      '---\nid: sales\ntitle: Продаж\nsection: sales\norder: 30\n'
      'modules: [trade]\n---\n'
      '## Документи\n\n'
      '### Реалізація товарів і послуг {#doc-trade.sales_invoice}\n\n'
      'Опис.\n',
});

const _journal = '/documents?type=trade.sales_invoice';

void main() {
  testWidgets('F1 on a journal puts the help over it; «←», Esc, Alt+← and the '
      'system «назад» each return to the same journal with the same row '
      'selected', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: _journal,
      help: _help(),
    );
    await app.journal.keys.send(LogicalKeyboardKey.arrowDown);
    await app.journal.keys.send(LogicalKeyboardKey.arrowDown);
    expect(app.journal.selectedId, 'doc-c');
    final help = app.harness(HelpPageHarness.kind);
    final ways = <String, Future<void> Function()>{
      '«←»': () => help.backButton.tap(),
      'Esc': help.escape,
      'Alt+←': help.back,
      'system': () async {
        await app.screen.first(PageBackKeysHarness.kind).systemBack();
      },
    };
    for (final MapEntry(key: way, value: back) in ways.entries) {
      await app.screen.keys.help();
      expect(app.location, startsWith(AppRoutes.helpRoot), reason: way);
      expect(help, showsText('Опис.'), reason: way);
      expect(help.backButtons, 1, reason: way);
      await back();
      expect(app.location, _journal, reason: way);
      expect(app.journal.selectedId, 'doc-c', reason: way);
    }
  });

  testWidgets('F1 in the help does nothing: a second help does not pile on '
      'the first, one «Назад» returns to the journal', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: _journal,
      help: _help(),
    );
    await app.screen.keys.help();
    final there = app.location;
    await app.screen.keys.help();
    await app.screen.keys.help();
    expect(app.location, there);
    await app.harness(HelpPageHarness.kind).escape();
    expect(app.location, _journal);
  });

  testWidgets('F1 on a form with unsaved changes: back from the help the '
      'form keeps what was typed, no question about saving', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.document(invoiceId),
      help: _help(),
    );
    final form = app.documentForm;
    await form.comment.enterText('Уточнити ціну');
    await app.screen.keys.help();
    expect(app.location, startsWith(AppRoutes.helpRoot));
    expect(form.leaveDialog.exists, isFalse);
    await app.harness(HelpPageHarness.kind).backButton.tap();
    expect(app.location, AppRoutes.document(invoiceId));
    expect(form.leaveDialog.exists, isFalse);
    expect(form.comment.text, 'Уточнити ціну');
    expect(rpc.count('doc.save'), 0);
  });
}
