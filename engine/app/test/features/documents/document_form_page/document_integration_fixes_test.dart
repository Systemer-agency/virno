// Tests the behaviour of the form: service documents are read-only, switching
// the URL to another document loads it, and references to documents of any type
// work. The ЄРПН state of tax invoices is an addition of `vat`:
// test/features/vat/erpn_strip/.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/pickers/pickers.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'document_integration_harness.dart';

const closingId = '0192f000-0000-7000-8000-0000000000f1';
const taxId = '0192f000-0000-7000-8000-0000000000f2';

final closingMeta = <String, Object?>{
  'code': 'month_closing',
  'label': 'Закриття місяця',
  'labelPlural': 'Закриття місяця',
  'module': 'closing',
  'system': true,
  'numberPrefix': 'ЗМ-',
  'fields': [
    {'name': 'period', 'label': 'Період', 'kind': 'PERIOD', 'required': true},
  ],
  'tables': [
    {
      'name': 'steps',
      'label': 'Кроки закриття',
      'fields': [
        {'name': 'label', 'label': 'Крок', 'kind': 'STRING'},
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': true,
};

final taxMeta = <String, Object?>{
  'code': 'vat.tax_invoice',
  'label': 'Податкова накладна',
  'labelPlural': 'Податкові накладні',
  'module': 'vat',
  'fields': [
    {
      'name': 'sourceDocument',
      'label': 'Документ першої події',
      'kind': 'REF',
      'refType': 'document',
      'refKind': 'DOCUMENT',
    },
  ],
  'tables': <JsonMap>[],
  'basedOn': ['trade.sales_invoice'],
  'postable': true,
};

JsonMap closingJson() => {
  'id': closingId,
  'type': 'month_closing',
  'org': orgId,
  'number': 'ЗМ-000003',
  'date': '2026-03-31',
  'status': 'POSTED',
  'version': 1,
  'header': {'period': '2026-03'},
  'tables': {
    'steps': [
      {'label': 'Нарахування амортизації'},
    ],
  },
  'totals': <String, Object?>{},
};

JsonMap taxJson(
  String erpnStatus, {
  int? daysLeft = 26,
  bool buyerRegisters = false,
}) => {
  'id': taxId,
  'type': 'vat.tax_invoice',
  'org': orgId,
  'number': 'ПН-000007',
  'date': '2026-03-15',
  'status': 'POSTED',
  'version': 2,
  'header': {
    'sourceDocument': invoiceId,
    r'sourceDocument$': 'Реалізація товарів і послуг РН-000012 від 15.03.2026',
  },
  'tables': <String, Object?>{},
  'totals': <String, Object?>{},
  'extra': {
    'erpn': {
      'status': erpnStatus,
      'statusLabel': erpnStatus == 'REGISTERED'
          ? 'Зареєстровано'
          : 'Не подано на реєстрацію',
      'regNumber': erpnStatus == 'REGISTERED' ? '9000000007' : null,
      'registeredAt': erpnStatus == 'REGISTERED' ? '2026-03-28' : null,
      'deadline': '2026-04-15',
      'daysLeft': erpnStatus == 'REGISTERED' ? null : daysLeft,
      'buyerRegisters': buyerRegisters,
      'daysLate': 0,
      'penalty': '0.00',
    },
  },
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.documentTypes', [...documentTypes, closingMeta, taxMeta])
  ..on(
    'doc.get',
    (p) => switch (p['id']) {
      closingId => {
        ...closingJson(),
        'availableActions': [
          for (final id in ['edit', 'post', 'unpost', 'markDeletion'])
            {'id': id, 'enabled': false, 'reason': _systemReason},
        ],
      },
      taxId => taxJson('NOT_SUBMITTED'),
      _ => invoiceJson(),
    },
  )
  ..on(
    'doc.list',
    (p) => page([
      {
        'id': invoiceId,
        'type': 'trade.sales_invoice',
        'typeLabel': 'Реалізація товарів і послуг',
        'number': 'РН-000012',
        'date': '2026-03-15',
        'status': 'POSTED',
        'total': '1440.00',
        r'counterparty$': 'ТОВ «Альфа»',
      },
      {
        'id': closingId,
        'type': 'month_closing',
        'typeLabel': 'Закриття місяця',
        'number': 'ЗМ-000003',
        'date': '2026-03-31',
        'status': 'POSTED',
      },
    ]),
  );

const _systemReason =
    'Документ «Закриття місяця» є службовим і змінюється лише своїм модулем';

void main() {
  testWidgets('a service document is read-only and explains why', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$closingId',
    );
    final form = app.documentForm;
    expect(form.systemNote, isShown);
    // The strip says why: the commands that change the document are not shown
    // as buttons, because the server reports them as unavailable
    // (`availableActions`).
    expect(form.hasMainButton, isFalse);
    expect(form.toolbarLabels, isNot(contains('Скасувати проведення')));
    expect(form.addRowButton, isNotShown);
    // The period field shows the month as ММ.РРРР.
    expect(form.field('period').text, '03.2026');
    expect(app.screen, showsText('03.2026'));
  });

  testWidgets('service document types are not offered for creation', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    final journal = app.journal;
    expect(journal.createButton.label, contains('Створити'));
    await journal.createButton.tap();
    final dialog = journal.createTypeDialog;
    expect(dialog, isShown);
    expect(dialog.labels, isNot(contains('Закриття місяця')));
    expect(dialog.labels.where((l) => l == 'Податкова накладна'), hasLength(1));
  });

  testWidgets('changing the URL to another document loads it', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    expect(app.screen, showsTextContaining('РН-000012', times: null));
    app.router.go('/documents/$taxId');
    await tester.pumpAndSettle();
    expect(app.screen, showsTextContaining('ПН-000007 від'));
    expect(app.screen, showsText('Податкова накладна'));
    expect(app.screen, hidesText('РН-000012 від 15.03.2026'));
    expect(rpc.lastParams('doc.get'), {'id': taxId});
  });

  testWidgets('a reference to any document lists documents of every type', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    final context = app.screen.first(WidgetHarness.ofType<Scaffold>()).element;
    final picked = pickReference(
      context,
      refType: FieldMeta.anyDocumentRef,
      refKind: FieldMeta.documentRefKind,
    );
    await tester.pumpAndSettle();
    final picker = app.screen.picker;
    expect(picker.title, 'Вибір документа');
    expect(app.screen, showsText('Вибір документа'));
    expect(rpc.lastParams('doc.list').containsKey('types'), isFalse);
    // Every type is listed, with its label in its own column.
    expect(picker, showsText('Вид документа'));
    // Double click activates the row (as Enter does).
    await picker.chooseText('ЗМ-000003');
    final choice = await picked;
    expect(choice?.id, closingId);
    expect(choice?.display, 'Закриття місяця ЗМ-000003 від 31.03.2026');
  });
}
