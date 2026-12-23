import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/documents/document_totals.dart';

Document _doc(
  String type,
  Map<String, String> totals, {
  Map<String, Object?> header = const {},
  String status = 'DRAFT',
}) => Document.fromJson({
  'id': '0192f000-0000-7000-8000-0000000000f1',
  'type': type,
  'org': '0192f000-0000-7000-8000-000000000001',
  'number': 'Д-000001',
  'date': '2026-03-15',
  'status': status,
  'version': 1,
  'header': header,
  'tables': <String, Object?>{},
  'totals': totals,
});

/// `meta.documentTypes[]` with `totalLabels` as the server sends them
/// (`ledgerd seed-demo`): every total that the type fills is labelled by its
/// owner, and a value that repeats another one names it (`duplicates`).
DocumentTypeMeta _meta(
  String code,
  List<(String, String)> labels, {
  Map<String, String> duplicates = const {},
  List<Map<String, Object?>> totals = const [],
  List<Map<String, Object?>> tables = const [],
}) => DocumentTypeMeta.fromJson({
  'code': code,
  'label': code,
  'totals': totals,
  'tables': tables,
  'totalLabels': [
    for (final (key, label) in labels)
      {'key': key, 'label': label, 'duplicates': ?duplicates[key]},
  ],
});

/// The totals of a trade document (the server's `TradeTotals::LABELS`).
const _trade = [
  ('amount', 'Сума без ПДВ'),
  ('vat', 'ПДВ'),
  ('total', 'Усього'),
  ('totalUah', 'Всього, грн'),
  ('baseUah', 'База ПДВ, грн'),
  ('vatUah', 'ПДВ, грн'),
];
final _sale = _meta('trade.sales_invoice', _trade);
final _receipt = _meta('trade.purchase_receipt', _trade);

void main() {
  test('a total is labelled as its type declares it', () {
    final doc = _doc('trade.sales_invoice', {
      'amount': '1200.00',
      'vat': '240.00',
      'total': '1440.00',
      'baseUah': '1200.00',
      'vatUah': '240.00',
    });
    expect(documentTotals(doc, meta: _sale).map((t) => t.label), [
      'Сума без ПДВ',
      'ПДВ',
      'Усього',
      'База ПДВ, грн',
      'ПДВ, грн',
    ]);
    // The same key means something else in another type.
    final opening = _meta('opening_balance', [
      ('dr', 'Дебет'),
      ('cr', 'Кредит'),
      ('difference', 'Різниця Дт − Кт'),
      ('total', 'Усього'),
    ]);
    final purchase = _meta('cash.currency_purchase', [
      ('currencyAmount', 'Сума у валюті'),
      ('nbuAmount', 'За курсом НБУ'),
      ('difference', 'Курсова різниця'),
      ('total', 'Сума, грн'),
    ]);
    expect(
      totalLabel(
        'difference',
        doc: _doc('opening_balance', {'difference': '0.00'}),
        meta: opening,
      ),
      'Різниця Дт − Кт',
    );
    expect(
      totalLabel(
        'difference',
        doc: _doc('cash.currency_purchase', {'difference': '-150.00'}),
        meta: purchase,
      ),
      'Курсова різниця',
    );
  });

  test('prices including VAT: the amount is not labelled «без ПДВ»', () {
    // 100 × 480.0000 with VAT included: VAT = 48 000 × 20 / 120 = 8 000.
    final doc = _doc(
      'trade.sales_invoice',
      {'amount': '48000.00', 'vat': '8000.00', 'total': '48000.00'},
      header: {'vatMode': 'INCLUDED'},
    );
    expect(totalLabel('amount', doc: doc, meta: _sale), 'Сума з ПДВ');
    final shown = documentTotals(doc, meta: _sale);
    // Amount repeats total, so the line is «У т. ч. ПДВ · Всього».
    expect(shown.map((t) => t.key), ['vat', 'total']);
    expect(shown.map((t) => t.label), ['У т. ч. ПДВ', 'Усього']);
    expect(shown.map((t) => t.text), ['8 000,00', '48 000,00']);
    for (final t in shown) {
      expect(t.label.contains('без ПДВ'), isFalse);
    }
  });

  // «Всього 20 000,00» without the currency, the hryvnias
  // only in the entries.
  test('a document in the contract currency shows the currency and the '
      'hryvnia total', () {
    // 20 000,00 USD × 41,40 = 828 000,00 грн; «Без ПДВ».
    final doc = _doc(
      'trade.sales_invoice',
      {
        'amount': '20000.00',
        'vat': '0.00',
        'total': '20000.00',
        'totalUah': '828000.00',
      },
      header: {
        'vatMode': 'EXCLUDED',
        'foreignCurrency': true,
        'currencyCode': 'USD',
      },
    );
    expect(documentCurrency(doc), 'USD');
    expect(documentTotals(doc, meta: _sale).map((t) => (t.label, t.text)), [
      ('Сума без ПДВ', '20\u00a0000,00 USD'),
      ('ПДВ', '0,00 USD'),
      ('Усього', '20\u00a0000,00 USD'),
      ('Всього, грн', '828\u00a0000,00'),
    ]);
    // A hryvnia document: no currency.
    final uah = _doc('trade.sales_invoice', {'total': '100.00'});
    expect(documentCurrency(uah), isNull);
  });

  test('prices excluding VAT: net amount, VAT on top and the total', () {
    // 2 × 600.0000 = 1 200.00 net; 20 % = 240.00; total 1 440.00.
    final doc = _doc(
      'trade.sales_invoice',
      {'amount': '1200.00', 'vat': '240.00', 'total': '1440.00'},
      header: {'vatMode': 'EXCLUDED'},
    );
    expect(documentTotals(doc, meta: _sale).map((t) => (t.label, t.text)), [
      ('Сума без ПДВ', '1 200,00'),
      ('ПДВ', '240,00'),
      ('Усього', '1 440,00'),
    ]);
  });

  test('an organization that is not a VAT payer sees no VAT figure', () {
    // ФОП-неплатник: 10 × 120.0000 = 1 200.00 «Без ПДВ» (ПКУ ст. 180, 183);
    // the server's totals are unchanged: amount = total, VAT 0.
    final doc = _doc(
      'trade.purchase_receipt',
      {'amount': '1200.00', 'vat': '0.00', 'total': '1200.00'},
      header: {'vatMode': 'NONE', 'orgVatPayer': false},
    );
    expect(orgIsNotVatPayer(doc), isTrue);
    expect(
      documentTotals(doc, meta: _receipt).map((t) => (t.key, t.label, t.text)),
      [('total', 'Усього', '1 200,00')],
    );
    // A non-payer's sale with a value that differs from the total (a services
    // table summed separately) shows «Сума», never «Сума без ПДВ».
    final odd = _doc(
      'trade.sales_invoice',
      {'amount': '900.00', 'vat': '0.00', 'total': '1200.00'},
      header: {'vatMode': 'NONE', 'orgVatPayer': 'false'},
    );
    expect(documentTotals(odd, meta: _sale).map((t) => t.label), [
      'Сума',
      'Усього',
    ]);
    // A VAT payer buying «Без ПДВ» from a non-payer still sees «ПДВ 0,00».
    final payer = _doc(
      'trade.purchase_receipt',
      {'amount': '1200.00', 'vat': '0.00', 'total': '1200.00'},
      header: {'vatMode': 'NONE', 'orgVatPayer': true},
    );
    expect(orgIsNotVatPayer(payer), isFalse);
    expect(documentTotals(payer, meta: _receipt).map((t) => t.key), [
      'amount',
      'vat',
      'total',
    ]);
  });

  test('a total that only repeats another figure is shown once', () {
    final accrualMeta = _meta(
      'payroll.accrual',
      [
        ('accrued', 'Нараховано'),
        ('militaryLevy', 'Військовий збір'),
        ('toPay', 'До виплати'),
        ('total', 'Усього'),
      ],
      duplicates: {'total': 'accrued'},
    );
    final countMeta = _meta(
      'inventory.count',
      [
        ('bookAmount', 'За обліком'),
        ('shortageAmount', 'Нестача'),
        ('surplusAmount', 'Надлишок'),
        ('total', 'Усього'),
      ],
      duplicates: {'total': 'bookAmount'},
    );
    final accrual = _doc('payroll.accrual', {
      'total': '86000.00',
      'accrued': '86000.00',
      'militaryLevy': '4300.00',
      'toPay': '66220.00',
    });
    expect(documentTotals(accrual, meta: accrualMeta).map((t) => t.label), [
      'Нараховано',
      'Військовий збір',
      'До виплати',
    ]);
    final count = _doc('inventory.count', {
      'bookAmount': '15000.00',
      'shortageAmount': '600.00',
      'surplusAmount': '0.00',
      'total': '15000.00',
    });
    expect(documentTotals(count, meta: countMeta).map((t) => t.label), [
      'За обліком',
      'Нестача',
      'Надлишок',
    ]);
    // The value is different, so it is shown: the total no longer repeats it.
    final other = _doc('payroll.accrual', {
      'total': '90000.00',
      'accrued': '86000.00',
    });
    expect(documentTotals(other, meta: accrualMeta).map((t) => t.label), [
      'Усього',
      'Нараховано',
    ]);
    // A type that declares no repeats shows every value.
    final sale = _doc('trade.sales_invoice', {
      'amount': '5.00',
      'total': '5.00',
    });
    expect(documentTotals(sale, meta: _sale).map((t) => t.key), [
      'amount',
      'total',
    ]);
  });

  test('the quantity is formatted as a quantity', () {
    final meta = _meta('assets.output', [('qty', 'Обсяг продукції')]);
    final output = _doc('assets.output', {'qty': '1250.500'});
    expect(documentTotals(output, meta: meta).single.text, '1 250,500');
    expect(documentTotals(output, meta: meta).single.label, 'Обсяг продукції');
  });

  // Per diem above the norm is «надміру витрачені кошти на відрядження»
  // (пп. 164.2.11, пп. 170.9.1 «а» ПКУ), not an additional benefit. The client
  // does not call the total `benefit` «Додаткове благо» itself; the name comes
  // from the server: the accrual's column `taxes.benefit`.
  test('the income without a payment is named by the server\'s model', () {
    final meta = DocumentTypeMeta.fromJson({
      'code': 'payroll.accrual',
      'label': 'Нарахування зарплати',
      // `benefit` is not declared, so the column of the same name labels it.
      'totalLabels': [
        {'key': 'accrued', 'label': 'Нараховано'},
        {'key': 'toPay', 'label': 'До виплати'},
      ],
      'tables': [
        {
          'name': 'taxes',
          'label': 'Податки й утримання',
          'fields': [
            {'name': 'accrued', 'label': 'Нараховано', 'kind': 'amount'},
            {
              'name': 'benefit',
              'label': 'Дохід без виплати (оподатковується)',
              'kind': 'amount',
            },
          ],
        },
      ],
    });
    final doc = _doc('payroll.accrual', {
      'accrued': '33000.00',
      'benefit': '1200.00',
      'toPay': '26000.00',
    });
    expect(
      totalLabel('benefit', doc: doc, meta: meta),
      'Дохід без виплати (оподатковується)',
    );
    expect(documentTotals(doc, meta: meta).map((t) => t.label), [
      'Нараховано',
      'Дохід без виплати (оподатковується)',
      'До виплати',
    ]);
    // A label the type declares wins over the column.
    final declared = _meta(
      'payroll.accrual',
      [
        ('accrued', 'Нараховано'),
        ('benefit', 'Дохід без виплати (оподатковується)'),
      ],
      tables: [
        {
          'name': 'taxes',
          'label': 'Податки й утримання',
          'fields': [
            {'name': 'benefit', 'label': 'Дохід без виплати', 'kind': 'amount'},
          ],
        },
      ],
    );
    expect(
      totalLabel('benefit', doc: doc, meta: declared),
      'Дохід без виплати (оподатковується)',
    );
    // A label in the model for a total takes precedence over the column.
    final labelled = DocumentTypeMeta.fromJson({
      'code': 'payroll.accrual',
      'label': 'Нарахування зарплати',
      'totals': [
        {'key': 'benefit', 'label': 'Надміру витрачені кошти'},
      ],
      'tables': [
        {
          'name': 'taxes',
          'label': 'Податки й утримання',
          'fields': [
            {'name': 'benefit', 'label': 'Дохід без виплати', 'kind': 'amount'},
          ],
        },
      ],
    });
    expect(
      totalLabel('benefit', doc: doc, meta: labelled),
      'Надміру витрачені кошти',
    );
  });

  test('labels from the metadata win; unknown keys fall back to the key', () {
    final meta = DocumentTypeMeta.fromJson({
      'code': 'trade.sales_invoice',
      'label': 'Реалізація',
      'totals': [
        {'key': 'amount', 'label': 'Сума за документом'},
      ],
    });
    final doc = _doc('trade.sales_invoice', {
      'amount': '1.00',
      'bonus': '2.00',
    });
    expect(totalLabel('amount', doc: doc, meta: meta), 'Сума за документом');
    expect(totalLabel('bonus', doc: doc, meta: meta), 'bonus');
  });

  test('a total the type declares as no amount is written by its kind: '
      'the worked days of a timesheet «134», not «134,00»', () {
    final meta = DocumentTypeMeta.fromJson({
      'code': 'hr.time_sheet',
      'label': 'Табель',
      'totalLabels': [
        {'key': 'total', 'label': 'Усього', 'kind': 'INT'},
      ],
    });
    final doc = _doc('hr.time_sheet', {'total': '134'});
    expect(documentTotals(doc, meta: meta).map((t) => (t.label, t.text)), [
      ('Усього', '134'),
    ]);
  });

  test('the cost a draft only estimates is marked «орієнтовно», a posted document shows the cost of its entries without the mark', () {
    final meta = DocumentTypeMeta.fromJson({
      'code': 'retail.transfer_in',
      'label': 'Передача товарів у магазин',
      'totalLabels': [
        {'key': 'sale', 'label': 'У цінах продажу'},
        {'key': 'costEstimate', 'label': 'Собівартість'},
        {'key': 'markupEstimate', 'label': 'Націнка'},
      ],
      'costColumns': [
        {'table': 'goods', 'column': 'costEstimate', 'total': 'costEstimate'},
        {
          'table': 'goods',
          'column': 'markupEstimate',
          'total': 'markupEstimate',
          'restOf': 'sale',
        },
      ],
    });
    const totals = {
      'sale': '500.00',
      'costEstimate': '316.00',
      'markupEstimate': '184.00',
    };
    expect(
      documentTotals(
        _doc('retail.transfer_in', totals),
        meta: meta,
      ).map((t) => t.label),
      ['У цінах продажу', 'Собівартість (орієнтовно)', 'Націнка (орієнтовно)'],
    );
    expect(
      documentTotals(
        _doc('retail.transfer_in', totals, status: 'POSTED'),
        meta: meta,
      ).map((t) => t.label),
      ['У цінах продажу', 'Собівартість', 'Націнка'],
    );
  });
}
