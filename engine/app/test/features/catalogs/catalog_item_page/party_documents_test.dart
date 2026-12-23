// Tests «Документи» of a counterparty card and of an employee card: every
// document where the item is a party, with its role (`doc.list {party}`). With
// a server older than the roles, a counterparty shows the documents where it is
// the party of the deal, without roles, and a note about that; an employee
// shows only the note.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/choice_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'counterparty_contracts_harness.dart';
import 'party_documents_harness.dart';

const _employeeId = '0192f000-0000-7000-8000-000000000701';
const _saleId = '0192f000-0000-7000-8000-000000000711';
const _paymentId = '0192f000-0000-7000-8000-000000000712';
const _withholdingId = '0192f000-0000-7000-8000-000000000713';

final _employeeType = <String, Object?>{
  'code': 'employee',
  'label': 'Працівник',
  'labelPlural': 'Працівники',
  'orgScoped': true,
  'fields': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
      'required': true,
    },
    {'name': 'tabNumber', 'label': 'Табельний номер', 'kind': 'STRING'},
  ],
};

final _employee = <String, Object?>{
  'id': _employeeId,
  'code': '0001',
  'name': 'Коваль Олена Петрівна',
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  // An employee of «ФОП Петренко», not of the active organization.
  'data': {'org': org2Id, r'org$': 'ФОП Петренко', 'tabNumber': '17'},
};

JsonMap _row(
  String id,
  String type,
  String typeLabel,
  String number,
  String date,
  String total, {
  String? role,
  String? roleLabel,
  String? field,
  String status = 'POSTED',
}) => {
  'id': id,
  'type': type,
  'typeLabel': typeLabel,
  'number': number,
  'date': date,
  'status': status,
  'deletionMark': false,
  'total': total,
  'counterparty': alphaId,
  r'counterparty$': 'ТОВ «Альфа»',
  'comment': '',
  'partyRole': ?role,
  r'partyRole$': ?roleLabel,
  'partyField': ?field,
};

/// The documents of «Альфа» in every role, as a server that knows the roles
/// lists them for `doc.list {party}`.
final _byParty = [
  _row(
    _saleId,
    'trade.sales_invoice',
    'Реалізація товарів і послуг',
    'РН-000012',
    '2026-03-15',
    '1440.00',
    role: 'BUYER',
    roleLabel: 'Покупець',
    field: 'counterparty',
  ),
  _row(
    _paymentId,
    'cash.bank_payment',
    'Списання з банківського рахунку',
    'СБ-000004',
    '2026-03-02',
    '900.00',
    role: 'SUPPLIER',
    roleLabel: 'Постачальник',
    field: 'counterparty',
    status: 'DRAFT',
  ),
  _row(
    _withholdingId,
    'payroll',
    'Нарахування зарплати',
    'НЗ-000003',
    '2026-03-31',
    '25000.00',
    role: 'PAYEE',
    roleLabel: 'Отримувач утримання',
    field: 'recipient',
  ),
];

/// The 1001 from a server older than the roles: `party` is an unknown param.
const _unknownParty = RpcException(
  code: RpcErrorCode.validation,
  message: 'Помилка перевірки даних',
  data: {
    'messages': [
      {
        'field': 'party',
        'message': 'Невідомий параметр «party». Допустимі параметри: org, …',
      },
    ],
  },
);

FakeRpc _rpc({bool oldServer = false}) {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [
      ...catalogTypes,
      contractType,
      _employeeType,
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on('catalog.get', (p) {
      final all = [...counterparties, ...contracts, _employee];
      return all.firstWhere((c) => c['id'] == p['id']);
    })
    ..on('doc.list', (p) {
      if (p.containsKey('party')) {
        if (oldServer) throw _unknownParty;
        return {
          'items': p['party'] == alphaId ? _byParty : <Object?>[],
          'total': p['party'] == alphaId ? _byParty.length : 0,
        };
      }
      // `{counterparty}`: the party of the deal only, no roles
      final deal = [
        for (final r in _byParty)
          if (r['partyField'] == 'counterparty')
            {
              for (final e in r.entries)
                if (!e.key.startsWith('partyRole') && e.key != 'partyField')
                  e.key: e.value,
            },
      ];
      return {'items': deal, 'total': deal.length};
    });
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] == 'contract') return page(const []);
    return base(p);
  });
  return rpc;
}

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc, String location) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(location));
  await tester.pumpAndSettle();
  return app;
}

/// The counterparty card with its tab «Документи» open.
Future<(TestApp, PartyDocumentsPanelHarness)> _documentsOf(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  final app = await _open(
    tester,
    rpc,
    AppRoutes.catalogItem('counterparty', alphaId),
  );
  final tabs = app.screen.first(SectionTabsHarness.kind);
  expect(tabs.labels, ['Договори', 'Документи']);
  expect(tabs.selectedLabel, 'Договори');
  await tabs.select('Документи');
  return (app, app.harness(PartyDocumentsPanelHarness.kind));
}

void main() {
  testWidgets('the counterparty card lists every document where it is a '
      'party, with its role', (tester) async {
    final rpc = _rpc();
    final (app, panel) = await _documentsOf(tester, rpc);
    final sent = rpc.lastParams('doc.list');
    expect(sent['party'], alphaId);
    expect(sent['org'], orgId);
    expect(sent.containsKey('counterparty'), isFalse);
    expect(sent.containsKey('partyRole'), isFalse);
    expect(panel, showsText('Документи з організацією ТОВ «Приклад Трейд»'));
    final table = panel.table;
    expect(table.columns, [
      '',
      'Дата',
      'Внутрішній №',
      'Вид документа',
      'Роль',
      'Сума',
    ]);
    expect(table.rowCount, 3);
    expect(table.rowWithText('РН-000012').cellTexts, contains('Покупець'));
    expect(table.rowWithText('СБ-000004').cellTexts, contains('Постачальник'));
    // A party in a row of a table part (an extra role), not the deal.
    expect(
      table.rowWithText('НЗ-000003').cellTexts,
      contains('Отримувач утримання'),
    );
    expect(panel.noRolesNotice.exists, isFalse);
  });

  testWidgets('the columns sort; Enter opens the document', (tester) async {
    final rpc = _rpc();
    final (app, panel) = await _documentsOf(tester, rpc);
    final table = panel.table;
    await table.sortBy('Дата');
    expect(table.row(0).cellTexts, contains('02.03.2026'));
    await table.sortBy('Дата');
    expect(table.row(0).cellTexts, contains('31.03.2026'));
    await table.sortBy('Роль');
    expect(table.row(0).cellTexts, contains('Отримувач утримання'));

    await table.rowWithText('СБ-000004').select();
    await panel.keys.enter();
    expect(app.location, AppRoutes.document(_paymentId));
  });

  testWidgets('F2 opens the document under the cursor', (tester) async {
    final rpc = _rpc();
    final (app, panel) = await _documentsOf(tester, rpc);
    await panel.table.rowWithText('РН-000012').select();
    await panel.keys.press(LogicalKeyboardKey.f2);
    expect(app.location, AppRoutes.document(_saleId));
  });

  testWidgets('without the mouse: Ctrl+PgDn from «Договори» to «Документи», '
      'the keyboard follows into the list, Enter opens', (tester) async {
    final rpc = _rpc();
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('counterparty', alphaId),
    );
    final tabs = app.screen.first(SectionTabsHarness.kind);
    await app.harness(CounterpartyContractsPanelHarness.kind).table.focus();
    await tabs.tabBar.next();
    expect(tabs.selectedLabel, 'Документи');
    final panel = app.harness(PartyDocumentsPanelHarness.kind);
    expect(
      panel.table.hasFocus,
      isTrue,
      reason: 'focused: ${app.screen.focusedDescription}',
    );
    await panel.keys.press(LogicalKeyboardKey.arrowDown);
    await panel.keys.enter();
    expect(app.location, AppRoutes.document(_paymentId));
    app.router.pop();
    await tester.pumpAndSettle();
    // Back in the card, Ctrl+PgUp from the list goes back to «Договори».
    await app.harness(PartyDocumentsPanelHarness.kind).table.focus();
    await tabs.tabBar.previous();
    expect(tabs.selectedLabel, 'Договори');
  });

  testWidgets('an older server: the documents of the deal without roles, '
      'and a word about it', (tester) async {
    final rpc = _rpc(oldServer: true);
    final (_, panel) = await _documentsOf(tester, rpc);
    final calls = rpc.paramsOf('doc.list');
    expect(calls.first['party'], alphaId);
    expect(calls.last['counterparty'], alphaId);
    expect(calls.last.containsKey('party'), isFalse);
    expect(panel.noRolesNotice, isShown);
    expect(panel.noRolesNotice, showsTextContaining('ролей сторін'));
    final table = panel.table;
    expect(table.columns, isNot(contains('Роль')));
    expect(table.rowCount, 2);
    expect(table.rowWithText('РН-000012'), isShown);
    expect(panel, hidesText('НЗ-000003'));
  });

  testWidgets('the employee card lists the documents of the employee', (
    tester,
  ) async {
    final rpc = _rpc()
      ..on(
        'doc.list',
        (p) => {
          'items': [
            _row(
              _withholdingId,
              'payroll',
              'Нарахування зарплати',
              'НЗ-000003',
              '2026-03-31',
              '25000.00',
              role: 'EMPLOYEE',
              roleLabel: 'Працівник',
              field: 'employee',
            ),
          ],
          'total': 1,
        },
      );
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('employee', _employeeId),
    );
    final panel = app.harness(PartyDocumentsPanelHarness.kind);
    expect(rpc.lastParams('doc.list')['party'], _employeeId);
    // These are the documents of the employee's own organization.
    expect(rpc.lastParams('doc.list')['org'], org2Id);
    expect(panel, showsText('Документи з організацією ФОП Петренко'));
    expect(
      panel.table.rowWithText('НЗ-000003').cellTexts,
      contains('Працівник'),
    );
    // No tabs: the documents are the only panel of the card.
    expect(app.screen.has(SectionTabsHarness.kind), isFalse);
  });

  testWidgets('the employee card with an older server: only the word', (
    tester,
  ) async {
    final rpc = _rpc(oldServer: true);
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('employee', _employeeId),
    );
    final panel = app.harness(PartyDocumentsPanelHarness.kind);
    expect(panel.unsupportedNotice, isShown);
    // `doc.list {counterparty}` would find nothing for an employee.
    expect(rpc.paramsOf('doc.list'), hasLength(1));
    expect(panel.table.rowCount, 0);
  });
}
