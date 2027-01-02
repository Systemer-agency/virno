// Tests that the responses arriving after a document form appears do not
// rebuild it: the «Друк» forms (`print.form.list`), the «Ввести на підставі»
// types (`doc.basedOnOption.list`), the XML for the DPS in «⋮»
// (`regforms.form.list`), and the postings and files of the panel each build
// only their own part. A full rebuild would cost the header 40–130 ms per
// response, two or three times right after the form appears, and what is typed
// in those milliseconds would arrive late.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'based_on_harness.dart';

const _journal = '/documents?type=trade.sales_invoice';

const _regform = {
  'code': 'J1201016',
  'title': 'Податкова накладна',
  'module': 'vat',
  'norm': 'наказ МФУ від 31.12.2015 № 1307',
  'periodKinds': ['MONTH'],
  'perDocument': 'trade.sales_invoice',
  'states': ['ORIGINAL'],
  'annexes': <Object?>[],
  'linked': <Object?>[],
};

/// The answers after `doc.get` wait for [gate].
FakeRpc _rpc(Completer<void> gate) {
  Future<Object?> later(Object? value) async {
    await gate.future;
    return value;
  }

  return standardRpc()
    ..onValue('meta.documentTypes', [
      for (final t in documentTypes)
        t['code'] == 'trade.sales_invoice'
            ? {
                ...t,
                'printForms': [
                  {
                    'code': 'trade.sales_waybill',
                    'label': 'Видаткова накладна',
                    'default': true,
                  },
                ],
              }
            : t,
    ])
    ..onValue('doc.list', page([invoiceJson(status: 'POSTED')]))
    ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
    ..onValue('doc.get', invoiceJson(status: 'POSTED'))
    ..on('doc.movements.get', (_) => later(movementsJson))
    ..on(
      'print.form.list',
      (_) => later([
        {
          'code': 'trade.services_act',
          'label': 'Акт надання послуг',
          'default': true,
        },
      ]),
    )
    ..on(
      'doc.basedOnOption.list',
      (_) => later([
        {
          'type': 'trade.goods_return',
          'label': 'Повернення від покупця',
          'available': true,
          'needsPost': false,
        },
      ]),
    )
    ..on('regforms.form.list', (_) => later([_regform]))
    ..on('attachment.list', (_) => later(page(const <Map<String, Object?>>[])));
}

/// The saved document opened from its journal, its form shown; then the
/// answers after it come. Returns the app and how many times the header was
/// built after the form was shown.
Future<(TestApp, int)> _answersAfterForm(WidgetTester tester) async {
  final gate = Completer<void>();
  final app = await pumpApp(tester, _rpc(gate), location: _journal);
  // The panel waits for its postings: its spinner turns until the gate.
  HarnessSettle.framesOnly();
  app.router.go('/documents/$invoiceId');
  await app.screen.settle();
  await app.screen.settle();
  expect(app.documentForm.field('counterparty'), isShown);
  final header = DocumentFormHarness.watchHeaderBuilds();
  gate.complete();
  HarnessSettle.reset();
  await app.screen.settle();
  header.stop();
  return (app, header.count);
}

void main() {
  testWidgets('the answers that come after the form do not build its header '
      'anew; «Друк» shows the forms of this document', (tester) async {
    final (app, headerBuilds) = await _answersAfterForm(tester);
    expect(headerBuilds, 0);
    final print = await app.documentForm.printButton.openMenu();
    expect(print.item(const Key('doc-print-form-trade.services_act')), isShown);
  });

  testWidgets('«⋮» shows the kinds of «Ввести на підставі» and the XML for '
      'the DPS that came after the form', (tester) async {
    final (app, headerBuilds) = await _answersAfterForm(tester);
    expect(headerBuilds, 0);
    await app.documentForm.openMore();
    final menu = BasedOnMenuHarness(tester);
    expect(menu.item(const Key('doc-regform-J1201016')), isShown);
    await menu.submenu.hover();
    expect(menu.option('trade.goods_return'), isShown);
  });

  testWidgets('a document with subconto is built once the chart of accounts '
      'is there: its answer does not build the form anew', (tester) async {
    final gate = Completer<void>();
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, _operationMeta])
      ..onValue('doc.list', page([invoiceJson()]))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
      ..onValue('doc.get', _operationJson)
      ..on('doc.recalculate', (p) => p['doc'])
      ..on('meta.accounts', (_) async {
        await gate.future;
        return _accounts;
      });
    // Starting from the journal of the same type keeps the section, and so the
    // accent of the page, unchanged.
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents?type=manual_operation',
    );
    HarnessSettle.framesOnly();
    final header = DocumentFormHarness.watchHeaderBuilds();
    app.router.go('/documents/$paymentId');
    await app.screen.settle();
    await app.screen.settle();
    gate.complete();
    HarnessSettle.reset();
    await app.screen.settle();
    header.stop();
    expect(app.documentForm.table('entries').rowCount, 2);
    // The header is built once, with the kinds of the subconto already known.
    // The shell, which takes the form's help topic and the section to
    // highlight, does not rebuild its page (`AppTheme.ground` gives the same
    // theme for the same section).
    expect(header.count, 1);
  });

  testWidgets('a chart of accounts that does not come is the error of the '
      'form with «Повторити», not a form with subconto of no kind', (
    tester,
  ) async {
    var calls = 0;
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, _operationMeta])
      ..onValue('doc.list', page([invoiceJson()]))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
      ..onValue('doc.get', _operationJson)
      ..on('doc.recalculate', (p) => p['doc'])
      ..on('meta.accounts', (_) async {
        if (calls++ == 0) {
          throw const RpcException(code: -32000, message: 'Сервер недоступний');
        }
        return _accounts;
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$paymentId');
    expect(app.documentForm.loadError, isShown);
    expect(app.documentForm.loadError.message, contains('Сервер недоступний'));
    expect(app.documentForm.loadError.canRetry, isTrue);
    // «Повторити» requests the chart again, because the provider kept its
    // error.
    await app.documentForm.loadError.retry();
    expect(calls, 2);
    expect(app.documentForm.loadError, isNotShown);
    expect(app.documentForm.table('entries').rowCount, 2);
  });
}

const _accounts = [
  {
    'code': '361',
    'name': 'Розрахунки з вітчизняними покупцями',
    'kind': 'AP',
    'parentCode': '36',
    'subconto': ['counterparty'],
  },
];

/// A manual accounting operation: the account of each line determines its
/// subconto.
const _operationMeta = <String, Object?>{
  'code': 'manual_operation',
  'label': 'Ручна операція',
  'labelPlural': 'Ручні операції',
  'module': 'engine',
  'fields': <Object?>[],
  'tables': [
    {
      'name': 'entries',
      'label': 'Проводки',
      'fields': [
        {'name': 'dr', 'label': 'Дт', 'kind': 'ACCOUNT', 'required': true},
        {
          'name': 'drSub1',
          'label': 'Аналітика Дт 1',
          'kind': 'REF',
          'subcontoOf': {'accountField': 'dr', 'index': 1},
        },
        {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': true,
};

const _operationJson = <String, Object?>{
  'id': paymentId,
  'type': 'manual_operation',
  'org': orgId,
  'number': 'РО-000001',
  'date': '2026-03-31',
  'status': 'DRAFT',
  'version': 1,
  'comment': '',
  'header': <String, Object?>{},
  'tables': {
    'entries': [
      {'dr': '361', 'drSub1': null, 'amount': '100.00'},
      {'dr': '361', 'drSub1': null, 'amount': '50.00'},
    ],
  },
  'totals': <String, Object?>{},
};
