import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

/// The type declares two forms; for this document only one applies
/// (`PrintForm::applies`).
JsonMap _type() => {
  ...salesInvoiceMeta,
  'printForms': [
    {
      'code': 'trade.sales_waybill',
      'label': 'Видаткова накладна',
      'default': true,
    },
    {
      'code': 'trade.services_act',
      'label': 'Акт надання послуг',
      'default': false,
    },
  ],
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.documentTypes', [_type()])
  ..onValue('doc.get', invoiceJson())
  ..onValue(
    'doc.list',
    page([
      {
        'id': invoiceId,
        'type': 'trade.sales_invoice',
        'typeLabel': 'Реалізація товарів і послуг',
        'number': 'РН-000012',
        'date': '2026-03-15',
        'status': 'DRAFT',
        'deletionMark': false,
        'total': '1440.00',
      },
    ]),
  )
  ..on(
    'print.form.list',
    (p) => [
      {
        'code': 'trade.services_act',
        'label': 'Акт надання послуг',
        'default': true,
      },
    ],
  );

void main() {
  testWidgets('the menu of a saved document lists the forms that apply to it', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    expect(rpc.lastParams('print.form.list'), {'document': invoiceId});
    final menu = await app.documentForm.printButton.openMenu();
    expect(menu.item(const Key('doc-print-form-trade.services_act')), isShown);
    expect(
      menu.item(const Key('doc-print-form-trade.sales_waybill')),
      isNotShown,
    );
  });

  testWidgets('the journal asks for the forms of the selected document', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents?type=trade.sales_invoice',
    );
    expect(rpc.lastParams('print.form.list'), {'document': invoiceId});
    final menu = await app.journal
        .byKey(SplitButtonHarness.kind, const Key('journal-print'))
        .openMenu();
    expect(
      menu.item(const Key('journal-print-form-trade.services_act')),
      isShown,
    );
    expect(
      menu.item(const Key('journal-print-form-trade.sales_waybill')),
      isNotShown,
    );
  });

  testWidgets('without an answer the forms of the type are offered', (
    tester,
  ) async {
    final rpc = _rpc()
      ..on('print.form.list', (_) => throw StateError('offline'));
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final menu = await app.documentForm.printButton.openMenu();
    expect(menu.item(const Key('doc-print-form-trade.sales_waybill')), isShown);
    expect(menu.item(const Key('doc-print-form-trade.services_act')), isShown);
  });

  testWidgets('«Друк» of a new document is unavailable and its tooltip says '
      'why, not the name of the form (w3-verify)', (tester) async {
    final rpc = _rpc()
      ..onValue('doc.new', {
        ...invoiceJson(id: null),
        'availableActions': [
          {
            'id': 'print',
            'enabled': false,
            'reason': 'Документ ще не записано',
          },
        ],
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice',
    );
    final print = app.documentForm.printButton;
    expect(print.isEnabled, isFalse);
    expect(print.hasTooltip('Документ ще не записано'), isTrue);
  });
}
