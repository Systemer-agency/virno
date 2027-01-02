// Tests the journal without a keyboard: one touch opens a document, a long
// press opens the menu of its row, «⋮» holds «Відкрити», «Скопіювати» and
// «Позначити на вилучення», a quick double click of a browser opens, and on a
// tablet held upright «Сума» stays in view. The rows are of a type that belongs
// to no real module: the journal knows no type by its code.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

final _rows = [
  {
    'id': invoiceId,
    'type': 'test_module.service_act',
    'typeLabel': 'Акт наданих послуг (тестовий модуль)',
    'number': 'АКТ-000001',
    'date': '2026-03-15',
    'status': 'POSTED',
    'deletionMark': false,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
    r'counterparty$role$': 'Замовник',
    'comment': 'Перша поставка',
    'businessState': {
      'code': 'UNCONFIRMED',
      'label': 'Не підтверджено',
      'outcome': 'WARNING',
    },
  },
  {
    'id': paymentId,
    'type': 'test_module.service_act',
    'typeLabel': 'Акт наданих послуг (тестовий модуль)',
    'number': 'АКТ-000002',
    'date': '2026-03-20',
    'status': 'DRAFT',
    'deletionMark': false,
    'total': '980.00',
    r'counterparty$': 'ТОВ «Бета»',
    'comment': 'Друга поставка з довгим коментарем',
  },
];

FakeRpc _rpc() => standardRpc()
  ..on('doc.list', (p) => {'items': _rows, 'total': 2})
  ..onValue('doc.get', invoiceJson(status: 'POSTED'));

void main() {
  // The widths of the columns follow their values, measured in the fonts of the
  // program.
  setUpAll(loadAppFonts);
  testWidgets('one touch of a finger opens the document', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    await app.journal.table.rowWithText('АКТ-000002').touch();
    expect(app.harness(InputModeScopeHarness.kind).mode, InputMode.touch);
    expect(app.location, '/documents/$paymentId');
  });

  testWidgets('the mouse: a click selects, a double click — even a quick '
      'one — opens (live-probe вада 3)', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    final row = app.journal.table.rowWithText('АКТ-000002');
    await row.click();
    expect(app.location, '/documents');
    expect(app.journal.selectedId, paymentId);
    await row.quickDoubleClick();
    expect(app.location, '/documents/$paymentId');
  });

  testWidgets('every command with a key has a target: «⋮» holds the rest', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    expect(journal.first(ActionHostHarness.kind).keyedWithoutTarget, isEmpty);
    final menu = await journal.moreActions.open();
    expect(menu.ids, ['open', 'copy', 'markDeletion', 'unpost']);
    expect(menu.labelOf('open'), 'Відкрити (F2)');
    expect(menu.labelOf('markDeletion'), 'Позначити на вилучення (Del)');
    await menu.choose('open');
    expect(app.location, '/documents/$invoiceId');
  });

  testWidgets('a long press: the menu of that very row, without the keys', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('doc.markDeleted', invoiceJson());
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    await journal.table.rowWithText('АКТ-000002').touchAndHold();
    expect(journal.selectedId, paymentId);
    final menu = journal.actionMenu;
    expect(menu.labelOf('markDeletion'), 'Позначити на вилучення');
    expect(menu.ids, contains('post'));
    await menu.touchEntry('markDeletion');
    await journal.deletionMarkDialog.confirm();
    expect(rpc.lastParams('doc.markDeleted'), {'id': paymentId, 'mark': true});
  });

  testWidgets('a narrow window keeps «Сума» in view (вада 11)', (tester) async {
    // On a tablet on its side, the columns, as wide as their values, fit it,
    // with «Сума» in its place. Held upright, the table is wider than the
    // window and puts the essential columns first (the next test).
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents',
      window: WindowSize.tabletLandscape,
    );
    final table = app.journal.table;
    expect(table.rightEdgeOf('Сума'), lessThanOrEqualTo(table.visibleWidth));
    expect(table.cell(0, 'Сума').text.replaceAll(RegExp(r'\s'), ''), '1440,00');
  });

  testWidgets('a tablet held upright (820 px) keeps «Сума» in view (вада '
      '11)', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents',
      window: WindowSize.tablet,
    );
    final table = app.journal.table;
    expect(table.scrollsHorizontally, isTrue);
    expect(table.shownColumns.take(5), [
      '',
      'Дата',
      'Внутрішній №',
      'Контрагент',
      'Сума',
    ]);
    expect(table.rightEdgeOf('Сума'), lessThanOrEqualTo(table.visibleWidth));
    expect(table.cell(0, 'Сума').text.replaceAll(RegExp(r'\s'), ''), '1440,00');
  });
}
