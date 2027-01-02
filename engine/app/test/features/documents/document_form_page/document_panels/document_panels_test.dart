// The postings panel is always at the bottom of a document form: open by
// default, on a draggable divider, with the account names, subconto, «Разом»
// and the drill-down to the account card.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui_prefs.dart';
import 'package:oblik/features/documents/document_form_page/document_form_page.dart';
import 'package:oblik/features/documents/document_form_page/document_panels/document_panels.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/app_fonts.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';

/// `doc.movements.get` as the server sends it: account names (`dr$`), subconto
/// ids (`drSub`) and names (`drSub$`).
final _movements = <String, Object?>{
  'gl': [
    {
      'lineNo': 1,
      'source': 'primary',
      'sourceLabel': 'Документ',
      'date': '2026-03-15',
      'dr': '361',
      r'dr$': 'Розрахунки з вітчизняними покупцями',
      'drSub': [alphaId, 'contract-5'],
      r'drSub$': ['ТОВ «Альфа»', 'Договір № 5'],
      'cr': '702',
      r'cr$': 'Дохід від реалізації товарів',
      'crSub': <String>[],
      r'crSub$': <String>[],
      'amount': '1440.00',
      'content': 'Реалізація товарів',
    },
    {
      'lineNo': 2,
      'source': 'inventory.costing',
      'sourceLabel': 'Собівартість списання',
      'date': '2026-03-15',
      'dr': '902',
      r'dr$': 'Собівартість реалізованих товарів',
      'drSub': <String>[],
      r'drSub$': <String>[],
      'cr': '281',
      r'cr$': 'Товари на складі',
      'crSub': [itemChairId, warehouseId],
      r'crSub$': ['Стілець офісний', 'Основний склад'],
      'amount': '300.00',
      'content': 'Собівартість',
    },
  ],
  // The server's total (`glTotal`): 1 440,00 + 300,00.
  'glTotal': {'amount': '1740.00'},
  'registers': movementsJson['registers'],
};

/// A currency purchase as `doc.movements.get` sends it: the GL entries with
/// their currency, `cash` with a currency code dimension, and `settlements`,
/// whose currency is that of the contract (`contract$currency`).
final _currencyMovements = <String, Object?>{
  'gl': [
    {
      'lineNo': 1,
      'source': 'primary',
      'sourceLabel': 'Документ',
      'date': '2026-03-15',
      'dr': '312',
      r'dr$': 'Поточні рахунки в іноземній валюті',
      'drSub': ['acc-usd'],
      r'drSub$': ['Валютний рахунок'],
      'cr': '333',
      r'cr$': 'Грошові кошти в дорозі в іноземній валюті',
      'crSub': <String>[],
      r'crSub$': <String>[],
      'amount': '4150.00',
      'curAmount': '100.00',
      'currency': 'USD',
      'content': 'Зарахування валюти',
    },
    {
      'lineNo': 2,
      'source': 'primary',
      'sourceLabel': 'Документ',
      'date': '2026-03-15',
      'dr': '333',
      r'dr$': 'Грошові кошти в дорозі в іноземній валюті',
      'drSub': <String>[],
      r'drSub$': <String>[],
      'cr': '311',
      r'cr$': 'Поточні рахунки в національній валюті',
      'crSub': ['acc-uah'],
      r'crSub$': ['Поточний рахунок'],
      'amount': '4200.00',
      'content': 'Списання гривні',
    },
  ],
  // The server's total (`glTotal`): 4 150,00 + 4 200,00, with the currency
  // amount of the only entry in USD.
  'glTotal': {'amount': '8350.00', 'curAmount': '100.00', 'currency': 'USD'},
  'registers': [
    {
      'register': 'cash',
      'label': 'Грошові кошти',
      'dims': [
        {'name': 'kind', 'label': 'Вид'},
        {'name': 'account', 'label': 'Рахунок / каса', 'refType': 'catalog'},
        {'name': 'currency', 'label': 'Валюта'},
      ],
      'resources': [
        {'name': 'amount', 'label': 'Сума, грн', 'kind': 'AMOUNT'},
        {
          'name': 'curAmount',
          'label': 'Сума у валюті рахунку',
          'kind': 'AMOUNT',
          'currencyOf': 'currency',
        },
      ],
      'rows': [
        {
          'date': '2026-03-15',
          'sign': -1,
          'kind': 'BANK',
          r'kind$': 'Банківський рахунок',
          'account': 'acc-uah',
          r'account$': 'Поточний рахунок',
          r'account$type': 'bank_account',
          'currency': 'UAH',
          'amount': '4200.00',
          'curAmount': '4200.00',
        },
        {
          'date': '2026-03-15',
          'sign': 1,
          'kind': 'BANK',
          r'kind$': 'Банківський рахунок',
          'account': 'acc-usd',
          r'account$': 'Валютний рахунок',
          r'account$type': 'bank_account',
          'currency': 'USD',
          'amount': '4150.00',
          'curAmount': '100.00',
        },
      ],
    },
    {
      'register': 'settlements',
      'label': 'Розрахунки з контрагентами',
      'dims': [
        {
          'name': 'counterparty',
          'label': 'Контрагент',
          'refType': 'counterparty',
        },
        {'name': 'contract', 'label': 'Договір', 'refType': 'contract'},
      ],
      'resources': [
        {'name': 'amount', 'label': 'Сума, грн', 'kind': 'AMOUNT'},
        {
          'name': 'curAmount',
          'label': 'Сума у валюті',
          'kind': 'AMOUNT',
          'currencyOf': 'contract',
        },
        {'name': 'vatAmount', 'label': 'ПДВ', 'kind': 'AMOUNT'},
      ],
      'rows': [
        {
          'date': '2026-03-15',
          'sign': 1,
          'counterparty': alphaId,
          r'counterparty$': 'ТОВ «Альфа»',
          'contract': 'contract-5',
          r'contract$': 'Договір № 5',
          'amount': '1440.00',
          'curAmount': '1440.00',
          'vatAmount': '240.00',
        },
        {
          'date': '2026-03-15',
          'sign': 1,
          'counterparty': alphaId,
          r'counterparty$': 'ТОВ «Альфа»',
          'contract': 'contract-usd',
          r'contract$': 'Контракт № E-1',
          r'contract$currency': 'USD',
          'amount': '4150.00',
          'curAmount': '100.00',
        },
      ],
    },
  ],
};

/// The window sizes that every screen is checked at (UX: «Перевіряй на
/// 1280×700, 1440×900, 1920×1080, 2560×1440»).
const _windows = [
  Size(1280, 700),
  Size(1440, 900),
  Size(1920, 1080),
  Size(2560, 1440),
];

FakeRpc _rpc({String status = 'POSTED'}) => standardRpc()
  ..onValue('doc.get', invoiceJson(status: status))
  ..onValue('doc.movements.get', _movements)
  ..onValue('links.get', relatedJson)
  ..onValue('doc.version.list', versionsJson)
  ..on('doc.save', (p) {
    final doc = recalcInvoice(Map<String, Object?>.from(p['doc']! as Map));
    return {
      ...doc,
      'version': ((doc['version'] as int?) ?? 0) + 1,
      'status': p['post'] == true ? 'POSTED' : 'DRAFT',
    };
  });

void main() {
  // How many rows and how much of an amount fit depends on the widths of the real
  // letters.
  setUpAll(loadAppFonts);

  testWidgets(
    'a posted document opens with its entries at the bottom, names and total',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final panels = app.documentForm.panels;

      expect(rpc.count('doc.movements.get'), 1);
      expect(panels.tabs, isShown);
      expect(app.screen, showsText('Дт/Кт (2)'));
      expect(app.screen, showsText('Товари на складах (1)'));
      expect(panels.summary, 'Проводок: 2 · Сума: ${Fmt.amount('1740.00')}');
      final gl = panels.glTable;
      expect(gl, showsText('ТОВ «Альфа» / Договір № 5'));
      // «Джерело» is the server's sourceLabel, not the code of the source.
      expect(gl, showsText('Документ'));
      expect(gl, showsText('Собівартість списання'));
      expect(gl, hidesText('inventory.costing'));
      expect(
        app.screen,
        showsTooltip(
          '361 Розрахунки з вітчизняними покупцями\n'
          'Подвійне клацання — картка рахунку',
        ),
      );
      expect(panels.glTotal, 'Разом: ${Fmt.amount('1740.00')}');
      // No entry has a quantity or a currency amount, so there are no such
      // columns.
      expect(gl, hidesText('Кількість'));
      expect(gl, hidesText('Вал. сума'));
    },
  );

  testWidgets('a draft says it is not posted; posting shows the entries', (
    tester,
  ) async {
    final rpc = _rpc(status: 'DRAFT');
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final panels = app.documentForm.panels;
    expect(panels.note('not-posted'), isShown);
    expect(rpc.count('doc.movements.get'), 0);

    await panels.postButton.tap();
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    // revision++ after posting reloads the panel without reopening the form.
    expect(rpc.count('doc.movements.get'), 1);
    expect(panels.glTable, isShown);
    expect(app.screen, showsText('Дт/Кт (2)'));
  });

  testWidgets('a new document explains when the entries appear', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice',
    );
    expect(app.documentForm.panels.note('new'), isShown);
    expect(rpc.count('doc.movements.get'), 0);
  });

  testWidgets(
    'double click on an account opens its card for the month with subconto and its names',
    (tester) async {
      final rpc = _rpc()..onValue('report.run', trialBalanceResult);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final cell = app.documentForm.panels.glTable.cell(0, 'Дт');
      expect(cell.text, '361');
      await cell.doubleTap();
      final uri = Uri.parse(app.location);
      expect(uri.path, '/reports/account_card');
      expect(uri.queryParameters, {
        'org': orgId,
        'from': '2026-03-01',
        'to': '2026-03-31',
        'account': '361',
        'sub1': alphaId,
        r'sub1$': 'ТОВ «Альфа»',
        'sub2': 'contract-5',
        r'sub2$': 'Договір № 5',
        'run': '1',
      });
    },
  );

  testWidgets('Enter on an entry offers the card, analysis and trial balance', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('report.run', trialBalanceResult);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final panels = app.documentForm.panels;
    final content = panels.glTable.cell(1, 'Зміст');
    expect(content.text, 'Собівартість');
    await content.tap();
    await panels.keys.enter();
    final menu = panels.drillMenu;
    expect(menu.title, 'Проводка № 2: Дт 902 Кт 281');
    expect(app.screen, showsText('Проводка № 2: Дт 902 Кт 281'));
    expect(
      menu.labels,
      contains('Картка рахунку 281 (Стілець офісний / Основний склад)'),
    );
    expect(
      app.screen,
      showsText('Картка рахунку 281 (Стілець офісний / Основний склад)'),
    );
    await menu.choose('ОСВ за рахунком 281');
    final uri = Uri.parse(app.location);
    expect(uri.path, '/reports/trial_balance');
    expect(uri.queryParameters['account'], '281');
    expect(uri.queryParameters['bySubconto'], '1');
  });

  // The account of `cash` is an item of any catalog (`refType`
  // «catalog»); Enter on its row opened «Сервер не містить довідника
  // «catalog»». The row names the catalog of its item (`account$type`).
  testWidgets('Enter on a money movement opens the card of its bank account', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('doc.movements.get', _currencyMovements);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final panels = app.documentForm.panels;
    await panels.tabs.select('Грошові кошти (2)');
    await panels.table.cell(1, 'Рахунок / каса').tap();
    await panels.keys.enter();
    expect(app.location, '/catalogs/bank_account/acc-usd');
  });

  testWidgets('a money movement whose row does not name the catalog of its '
      'account opens nothing', (tester) async {
    final registers = _currencyMovements['registers']! as List;
    final cash = Map<String, Object?>.from(registers.first as Map);
    cash['rows'] = [
      for (final r in cash['rows']! as List)
        Map<String, Object?>.from(r as Map)..remove(r'account$type'),
    ];
    final rpc = _rpc()
      ..onValue('doc.movements.get', {
        'gl': _currencyMovements['gl'],
        'registers': [cash],
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final panels = app.documentForm.panels;
    await panels.tabs.select('Грошові кошти (2)');
    await panels.table.cell(1, 'Рахунок / каса').tap();
    await panels.keys.enter();
    expect(app.location, '/documents/$invoiceId');
  });

  test('a rate in basis points reads as a percent', () {
    expect(basisPointsText(2000), '20 %');
    expect(basisPointsText('700'), '7 %');
    expect(basisPointsText(1250), '12,5 %');
    expect(basisPointsText(0), '0 %');
  });

  // «Напрям OUT», «Подія NOT_OBJECT», «Ставка, б.п. 2000».
  testWidgets('register movements show the names of codes and the rate as '
      'a percent', (tester) async {
    final rpc = _rpc()
      ..onValue('doc.movements.get', {
        'gl': _movements['gl'],
        'registers': [
          {
            'register': 'vat_events',
            'label': 'Події ПДВ',
            'dims': [
              {'name': 'direction', 'label': 'Напрям'},
              {'name': 'event', 'label': 'Подія'},
            ],
            'resources': [
              {'name': 'vatAmount', 'label': 'ПДВ', 'kind': 'AMOUNT'},
              {
                'name': 'rateBp',
                'label': 'Ставка ПДВ',
                'kind': 'INT',
                'basisPoints': true,
              },
            ],
            'rows': [
              {
                'date': '2026-03-15',
                'sign': 1,
                'direction': 'OUT',
                r'direction$': "Податкові зобов'язання (постачання)",
                'event': 'SHIPMENT',
                r'event$': 'Відвантаження',
                'vatAmount': '240.00',
                'rateBp': 2000,
              },
            ],
          },
        ],
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    await app.documentForm.panels.tabs.select('Події ПДВ (1)');
    expect(app.screen, showsText("Податкові зобов'язання (постачання)"));
    expect(app.screen, showsText('Відвантаження'));
    expect(app.screen, showsText('20 %'));
    expect(app.screen, hidesText('OUT'));
    expect(app.screen, hidesText('2000'));
  });

  // «поміняй місцями стовбчики "сума грн" і "сума у валюті
  // рахунку"» — one rule for every table, by `currencyOf`.
  testWidgets('money movements read currency, amount in it, then hryvnias; '
      'a hryvnia row leaves the amount in the currency blank', (tester) async {
    final rpc = _rpc()..onValue('doc.movements.get', _currencyMovements);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final panels = app.documentForm.panels;

    await panels.tabs.select('Грошові кошти (2)');
    final cash = panels.table;
    expect(cash.columns, [
      'Дата',
      'Вид руху',
      'Вид',
      'Рахунок / каса',
      'Валюта',
      'Сума у валюті рахунку',
      'Сума, грн',
    ]);
    // The hryvnia account: the amount in the currency would repeat 4 200,00.
    expect(cash.cell(0, 'Валюта').text, 'UAH');
    expect(cash.cell(0, 'Сума у валюті рахунку').text, '');
    expect(cash.cell(0, 'Сума, грн').text, Fmt.amount('4200.00'));
    // The dollar account: 100,00 USD, that is 4 150,00 грн.
    expect(cash.cell(1, 'Валюта').text, 'USD');
    expect(cash.cell(1, 'Сума у валюті рахунку').text, Fmt.amount('100.00'));
    expect(cash.cell(1, 'Сума, грн').text, Fmt.amount('4150.00'));

    // The currency of a settlement is that of its contract.
    await panels.tabs.select('Розрахунки з контрагентами (2)');
    final settlements = panels.table;
    expect(settlements.columns, [
      'Дата',
      'Вид руху',
      'Контрагент',
      'Договір',
      'Валюта',
      'Сума у валюті',
      'Сума, грн',
      'ПДВ',
    ]);
    expect(settlements.cell(0, 'Валюта').text, '');
    expect(settlements.cell(0, 'Сума у валюті').text, '');
    expect(settlements.cell(0, 'Сума, грн').text, Fmt.amount('1440.00'));
    expect(settlements.cell(1, 'Валюта').text, 'USD');
    expect(settlements.cell(1, 'Сума у валюті').text, Fmt.amount('100.00'));
  });

  testWidgets('a currency entry shows its currency and amount before '
      'the hryvnias', (tester) async {
    final rpc = _rpc()..onValue('doc.movements.get', _currencyMovements);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final gl = app.documentForm.panels.glTable;
    expect(gl.columns, [
      '№',
      'Дт',
      'Аналітика Дт',
      'Кт',
      'Аналітика Кт',
      'Валюта',
      'Сума у валюті',
      'Сума, грн',
      'Зміст',
      'Джерело',
    ]);
    expect(gl.cell(0, 'Валюта').text, 'USD');
    expect(gl.cell(0, 'Сума у валюті').text, Fmt.amount('100.00'));
    expect(gl.cell(0, 'Сума, грн').text, Fmt.amount('4150.00'));
    // The currency columns of a hryvnia entry are empty.
    expect(gl.cell(1, 'Валюта').text, '');
    expect(gl.cell(1, 'Сума у валюті').text, '');
    expect(gl.cell(1, 'Сума, грн').text, Fmt.amount('4200.00'));
  });

  testWidgets('the analytics R of a side follows its subconto: the cost '
      'object, then the dimensions; each on its line in the tooltip', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('doc.movements.get', {
        'gl': [
          {
            'lineNo': 1,
            'source': 'primary',
            'sourceLabel': 'Документ',
            'date': '2026-03-20',
            'dr': '23',
            r'dr$': 'Виробництво',
            'drSub': ['item-dev'],
            r'drSub$': ['Розробка'],
            'cr': '631',
            r'cr$': 'Розрахунки з вітчизняними постачальниками',
            'crSub': [alphaId],
            r'crSub$': ['ТОВ «Альфа»'],
            'amount': '12000.00',
            'content': '',
            'drAnalytics': [
              {
                'analyticType': 'cost_object',
                r'analyticType$': 'Об\'єкт витрат',
                'value': 'obj-alpha',
                r'value$': 'Альфа: мобільний застосунок',
                'costObject': true,
              },
              {
                'analyticType': 'user.t1',
                r'analyticType$': 'Напрям бізнесу',
                'value': 'dir-mobile',
                r'value$': 'Мобільні',
                'costObject': false,
              },
            ],
          },
        ],
        'registers': <Object?>[],
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final gl = app.documentForm.panels.glTable;
    expect(
      gl.cell(0, 'Аналітика Дт').text,
      'Розробка · об\'єкт витрат «Альфа: мобільний застосунок» · '
      'Напрям бізнесу = Мобільні',
    );
    expect(gl.cell(0, 'Аналітика Кт').text, 'ТОВ «Альфа»');
  });

  testWidgets(
    'class 8: the analytics R of the function account stands with «Рахунок витрат» — the closing reads it there',
    (tester) async {
      final rpc = _rpc()
        ..onValue('doc.movements.get', {
          'gl': [
            {
              'lineNo': 1,
              'source': 'primary',
              'sourceLabel': 'Документ',
              'date': '2026-01-31',
              'dr': '84',
              r'dr$': 'Інші операційні витрати',
              'drSub': <String>[],
              r'drSub$': <String>[],
              'cr': '441',
              r'cr$': 'Прибуток нерозподілений',
              'crSub': <String>[],
              r'crSub$': <String>[],
              'amount': '1000.00',
              'content': '',
              'origin': '92',
              r'origin$': 'Адміністративні витрати',
              'originAnalytics': [
                {
                  'analyticType': 'user.t1',
                  r'analyticType$': 'Проєкт',
                  'value': 'p1',
                  r'value$': 'Сонячна станція',
                  'costObject': false,
                },
              ],
            },
          ],
          'registers': <Object?>[],
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final gl = app.documentForm.panels.glTable;
      expect(
        gl.cell(0, 'Рахунок витрат').text,
        '92 · Проєкт = Сонячна станція',
      );
      expect(gl.cell(0, 'Аналітика Дт').text, '');
    },
  );

  testWidgets('class 8: «Рахунок витрат» shows the expense account by '
      'function of an entry on class 8', (tester) async {
    Map<String, Object?> entry(String dr, String? origin, String amount) => {
      'lineNo': 1,
      'source': 'primary',
      'sourceLabel': 'Документ',
      'date': '2026-10-31',
      'dr': dr,
      r'dr$': dr == '811'
          ? 'Виплати за окладами й тарифами'
          : 'Відрахування на загальнообов\'язкове державне соціальне '
                'страхування',
      'drSub': <String>[],
      r'drSub$': <String>[],
      'cr': dr == '811' ? '661' : '651',
      r'cr$': '',
      'crSub': <String>[],
      r'crSub$': <String>[],
      'amount': amount,
      'content': '',
      'origin': ?origin,
      if (origin != null)
        r'origin$': origin == '92' ? 'Адміністративні витрати' : 'Виробництво',
    };
    final rpc = _rpc()
      ..onValue('doc.movements.get', {
        'gl': [
          entry('811', '92', '20000.00'),
          entry('811', '23', '15000.00'),
          entry('821', '92', '4400.00'),
        ],
        'registers': <Object?>[],
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final gl = app.documentForm.panels.glTable;
    expect(gl.columns, [
      '№',
      'Дт',
      'Аналітика Дт',
      'Рахунок витрат',
      'Кт',
      'Аналітика Кт',
      'Сума',
      'Зміст',
      'Джерело',
    ]);
    expect(gl.cell(0, 'Рахунок витрат').text, '92');
    expect(gl.cell(1, 'Рахунок витрат').text, '23');
    expect(gl.cell(2, 'Рахунок витрат').text, '92');
  });

  testWidgets(
    'collapsed state and the last tab are remembered for the next document',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final panels = app.documentForm.panels;
      await panels.tabs.select('Товари на складах (1)');
      expect(app.screen, showsText('Вибуття'));
      expect(
        app.store.getString('ui.pref.docForm.panelTab.trade.sales_invoice'),
        jsonEncode('stock'),
      );

      await panels.toggle();
      expect(app.screen, hidesText('Вибуття'));
      expect(panels.tabs, isShown);
      final stored = jsonDecode(
        app.store.getString('ui.pref.split.docForm.bottom')!,
      ) as Map;
      expect(stored['c'], isTrue);

      // Another form of the same type opens collapsed, with the register tab
      // chosen.
      app.router.go('/documents');
      rpc.onValue('doc.list', page([]));
      await tester.pumpAndSettle();
      app.router.go('/documents/$invoiceId');
      await tester.pumpAndSettle();
      expect(app.screen, hidesText('Вибуття'));
      await app.documentForm.panels.toggle();
      expect(app.screen, showsText('Вибуття'));
    },
  );

  testWidgets('Ctrl+Shift+D opens a collapsed panel; Esc goes back', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      store: {
        'session.period': '2026-03',
        'ui.pref.split.docForm.bottom': jsonEncode({'f': 0.3, 'c': true}),
      },
    );
    final form = app.documentForm;
    expect(form.panels.glTable, isNotShown);
    await form.togglePostings();
    expect(form.panels.glTable, isShown);

    // Esc inside the panel returns to the document instead of closing it.
    await form.keys.escape();
    expect(app.location, '/documents/$invoiceId');
    expect(app.screen, hidesText('Закрити документ?'));
  });

  testWidgets(
    'Ctrl+Shift+D follows a collapsed state restored from the base after start',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
      );
      final form = app.documentForm;
      expect(form.panels.glTable, isShown);
      // The shell applies `ui.prefs.get` of the database after the form is
      // built (a reload of the page), and the panel collapses.
      ProviderScope.containerOf(
        app.screen.first(WidgetHarness.ofType<Scaffold>()).element,
      ).read(layoutPrefsProvider.notifier).restore({
        'split.docForm.bottom': {'f': 0.3, 'c': true},
      });
      await tester.pumpAndSettle();
      expect(form.panels.glTable, isNotShown);

      await form.togglePostings();
      expect(form.panels.glTable, isShown);
    },
  );

  testWidgets('a document without postings has a low panel of its own', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1280, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
    var app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice',
    );
    expect(app.documentForm.split.id, docFormDraftSplitId);
    final draftPanel = app.documentForm.panels.height;

    app = await pumpApp(tester, _rpc(), location: '/documents/$invoiceId');
    expect(app.documentForm.split.id, docFormSplitId);
    expect(app.documentForm.panels.height, greaterThan(draftPanel));
  });

  // The title bar has no button «Дт/Кт»: the tabs of the panel are always under
  // the form, and the key toggles it.
  testWidgets('no button «Дт/Кт»: Ctrl+Shift+D toggles the panel', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    expect(form.page.actionLabels, isNot(contains('Дт/Кт')));
    expect(form.panels.glTable, isShown);
    // The first press moves the focus into the open panel, the second
    // collapses it.
    await form.togglePostings();
    await form.togglePostings();
    expect(form.panels.glTable, isNotShown);
    await form.togglePostings();
    expect(form.panels.glTable, isShown);
  });

  testWidgets('unsaved changes of a posted document are flagged in the panel', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    expect(form.panels.note('stale'), isNotShown);
    await form.comment.enterText('Уточнення');
    expect(form.panels.note('stale'), isShown);
  });

  testWidgets('a phone: the collapsed card of an entry shows its amount', (
    tester,
  ) async {
    // The card of an entry must not read «1 · 361 · 702» with no amount on the
    // right. The entry of the cost has a quantity, so «Кількість» is the last
    // number of the table; being empty in the other entries, it is no amount
    // for the card.
    final withQty = <String, Object?>{
      ..._movements,
      'gl': [
        for (final g in _movements['gl']! as List)
          {...g as Map<String, Object?>, if (g['lineNo'] == 2) 'qty': '2.000'},
      ],
    };
    final app = await pumpApp(
      tester,
      _rpc()..onValue('doc.movements.get', withQty),
      location: '/documents/$invoiceId',
      window: WindowSize.phone,
    );
    // The postings are under the form in the one scroll of a phone.
    await app.documentForm.body.scrollToEnd();
    final gl = app.documentForm.panels.glTable;
    await gl.ensureVisible();
    expect(gl.showsCards, isTrue);
    for (final (i, amount) in [(0, '1440.00'), (1, '300.00')]) {
      final card = gl.card(i);
      expect(card.places.amount, 'Сума');
      expect(card.amount, Fmt.amount(amount));
    }
  });

  testWidgets('a phone: the card of a movement shows the amount in hryvnias, '
      'not the last number of the register', (tester) async {
    // In the other tabs of the panel too, the last number is not the amount:
    // the last resource of «Розрахунки з контрагентами» is «ПДВ», of «Грошові
    // кошти» it is «Сума у валюті рахунку».
    final app = await pumpApp(
      tester,
      _rpc()..onValue('doc.movements.get', _currencyMovements),
      location: '/documents/$invoiceId',
      window: WindowSize.phone,
    );
    // The postings are under the form in the one scroll of a phone.
    await app.documentForm.body.scrollToEnd();
    final panels = app.documentForm.panels;
    for (final register in ['settlements', 'cash']) {
      await panels.showRegister(register);
      final table = panels.table;
      await table.ensureVisible();
      expect(table.showsCards, isTrue);
      expect(table.card(0).places.amount, 'Сума, грн', reason: register);
    }
    expect(panels.table.card(1).amount, Fmt.amount('4150.00'));
  });

  group("«Пов'язані документи»", () {
    const rootId = 'doc-customer-invoice-3';
    const root = 'Рахунок на оплату покупцю РП-000003 від 10.03.2026';
    const sale = 'Реалізація товарів і послуг РН-000012 від 15.03.2026';
    const pay = 'Надходження на банківський рахунок НБ-000004 від 20.03.2026';
    // The «на підставі» chain as `links.get` returns it: the invoice, the
    // form's sale under it, the payment marked for deletion.
    final related = <String, Object?>{
      'roots': [
        {
          'id': rootId,
          'type': 'trade.customer_invoice',
          'typeLabel': 'Рахунок на оплату покупцю',
          'number': 'РП-000003',
          'date': '2026-03-10',
          'status': 'DRAFT',
          'deletionMark': false,
          'total': '1440.00',
          'counterparty': alphaId,
          r'counterparty$': 'ТОВ «Альфа»',
          'current': false,
          'children': [
            {
              'id': invoiceId,
              'type': 'trade.sales_invoice',
              'typeLabel': 'Реалізація товарів і послуг',
              'number': 'РН-000012',
              'date': '2026-03-15',
              'status': 'POSTED',
              'deletionMark': false,
              'total': '1440.00',
              'counterparty': alphaId,
              r'counterparty$': 'ТОВ «Альфа»',
              'current': true,
              'children': <JsonMap>[],
            },
            {
              'id': paymentId,
              'type': 'cash.bank_receipt',
              'typeLabel': 'Надходження на банківський рахунок',
              'number': 'НБ-000004',
              'date': '2026-03-20',
              'status': 'DRAFT',
              'deletionMark': true,
              'total': '1440.00',
              'counterparty': alphaId,
              r'counterparty$': 'ТОВ «Альфа»',
              'current': false,
              'children': <JsonMap>[],
            },
          ],
        },
      ],
    };
    // The form's document alone.
    final alone = <String, Object?>{
      'roots': [
        {
          'id': invoiceId,
          'type': 'trade.sales_invoice',
          'number': 'РН-000012',
          'date': '2026-03-15',
          'status': 'POSTED',
          'current': true,
          'children': <JsonMap>[],
        },
      ],
    };

    testWidgets("the tab is «Пов'язані документи», its hint the term of BAS; "
        'a row says the document, whom it concerns, the total and the '
        'state; the marked one is struck through with its mark', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        _rpc()
          ..onValue('links.get', related)
          ..onValue('meta.documentTypes', [
            ...documentTypes,
            {
              ...documentTypes.first,
              'code': 'trade.customer_invoice',
              'postable': false,
            },
          ]),
        location: '/documents/$invoiceId',
      );
      final panels = app.documentForm.panels;
      expect(panels.tabs.labels, contains("Пов'язані документи"));
      expect(panels.tabs.labels, isNot(contains('Структура')));
      expect(
        panels.tabs.tooltips[panels.tabs.labels.indexOf("Пов'язані документи")],
        'Структура підпорядкованості',
      );

      await panels.showRelated();
      final tree = panels.relatedTree;
      expect(tree.rows, [root, sale, pay]);
      expect(tree.depths, [0, 1, 1]);
      expect(tree.table.columns, ['Документ', 'Контрагент', 'Сума', 'Стан']);
      expect(tree.cell(root, 'Контрагент'), 'ТОВ «Альфа»');
      expect(tree.cell(root, 'Сума'), Fmt.amount('1440.00'));
      expect(tree.cell(sale, 'Стан'), 'Проведено');
      // An invoice to a customer is never posted: it is no draft.
      expect(tree.cell(root, 'Стан'), 'Записано');
      // The form's document is in bold, with the cursor on it.
      expect(tree.isBold(sale), isTrue);
      expect(tree.isBold(root), isFalse);
      expect(tree.current, sale);
      // The deletion mark is stated and the row is struck through.
      expect(tree.cell(pay, 'Стан'), 'Позначено на вилучення');
      expect(tree.isStruck(pay), isTrue);
      expect(tree.isStruck(root), isFalse);
    });

    testWidgets('without a mouse: «⋮ → Структура підпорядкованості» puts the '
        'keyboard on the row of the form, ↑ and Enter open the invoice, '
        '«Назад» comes to the same tab and row', (tester) async {
      // The invoice is marked for deletion in its own form, and the tree read
      // after «Назад» says so.
      final marked = <String, Object?>{
        'roots': [
          {
            ...asJsonMap((related['roots']! as List<Object?>).first),
            'deletionMark': true,
          },
        ],
      };
      var reads = 0;
      final rpc = _rpc()
        ..on('links.get', (_) => ++reads == 1 ? related : marked)
        ..on('doc.get', (p) => invoiceJson(id: p['id']! as String));
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.openPanel('related');
      final tree = form.panels.relatedTree;
      expect(tree.hasFocus, isTrue);
      expect(tree.current, sale);

      await tree.press(LogicalKeyboardKey.arrowDown);
      expect(tree.current, pay);
      await tree.press(LogicalKeyboardKey.home);
      expect(tree.current, root);
      // ← closes the root, → opens it again: the tree of the standard
      await tree.press(LogicalKeyboardKey.arrowLeft);
      expect(tree.rows, [root]);
      await tree.press(LogicalKeyboardKey.arrowRight);
      expect(tree.rows, [root, sale, pay]);

      await tree.press(LogicalKeyboardKey.enter);
      expect(app.location, '/documents/$rootId');

      await app.documentForm.close();
      expect(app.location, '/documents/$invoiceId');
      final back = app.documentForm.panels.relatedTree;
      expect(back.isVisible, isTrue);
      expect(back.current, root);
      expect(back.hasFocus, isTrue);
      expect(back.isStruck(root), isTrue);
      expect(back.cell(root, 'Стан'), 'Позначено на вилучення');
    });

    testWidgets("alone in the tree: «Пов'язаних документів немає» and "
        '«Створити на підставі…» with the kinds of «⋮»', (tester) async {
      final rpc = _rpc()
        ..onValue('links.get', alone)
        ..onValue('doc.basedOnOption.list', [
          {
            'type': 'cash.bank_receipt',
            'label': 'Надходження на банківський рахунок',
            'available': true,
            'needsPost': false,
          },
        ])
        ..onValue('doc.new', {
          'type': 'cash.bank_receipt',
          'org': orgId,
          'date': '2026-03-20',
          'status': 'DRAFT',
          'header': {'counterparty': alphaId, r'counterparty$': 'ТОВ «Альфа»'},
          'tables': <String, Object?>{},
          'totals': <String, Object?>{},
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final panels = app.documentForm.panels;
      await panels.showRelated();
      expect(
        panels.note('no-related').text,
        contains("Пов'язаних документів немає"),
      );
      expect(panels.relatedTree.exists, isFalse);
      final button = panels.relatedBasedOn;
      expect(button.label, contains('Створити на підставі…'));
      final menu = await button.openMenu();
      await menu.choose(const Key('based-on-cash.bank_receipt'));
      expect(rpc.lastParams('doc.new'), {
        'type': 'cash.bank_receipt',
        'org': orgId,
        'basedOn': invoiceId,
        'date': '2026-03-20',
      });
      expect(
        app.location,
        '/documents/new/cash.bank_receipt?basedOn=$invoiceId',
      );
    });

    testWidgets('alone, without a mouse: «⋮ → Структура підпорядкованості» '
        'puts the keyboard on «Створити на підставі…», Enter opens its '
        'kinds, ↓ Enter enters one', (tester) async {
      final rpc = _rpc()
        ..onValue('links.get', alone)
        ..onValue('doc.basedOnOption.list', [
          {
            'type': 'cash.bank_receipt',
            'label': 'Надходження на банківський рахунок',
            'available': true,
            'needsPost': false,
          },
        ])
        ..onValue('doc.new', {
          'type': 'cash.bank_receipt',
          'org': orgId,
          'date': '2026-03-20',
          'status': 'DRAFT',
          'header': {'counterparty': alphaId, r'counterparty$': 'ТОВ «Альфа»'},
          'tables': <String, Object?>{},
          'totals': <String, Object?>{},
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.openPanel('related');
      final button = form.panels.relatedBasedOn;
      expect(button.hasFocus, isTrue);
      await button.press(LogicalKeyboardKey.enter);
      await button.press(LogicalKeyboardKey.arrowDown);
      await button.press(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('doc.new')['basedOn'], invoiceId);
      expect(
        app.location,
        '/documents/new/cash.bank_receipt?basedOn=$invoiceId',
      );
    });

    testWidgets('alone, then «Дт/Кт» and back: the one focus node of the '
        'panel gives every tab its own keys', (tester) async {
      final rpc = _rpc()
        ..onValue('links.get', alone)
        ..onValue('doc.basedOnOption.list', [
          {
            'type': 'cash.bank_receipt',
            'label': 'Надходження на банківський рахунок',
            'available': true,
            'needsPost': false,
          },
        ]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.openPanel('related');
      expect(form.panels.relatedBasedOn.hasFocus, isTrue);

      // The empty tab put its own handler on the panel's node; the table of the
      // entries takes the node back with its keys.
      await form.openPanel('movements');
      final gl = form.panels.glTable;
      expect(gl.hasFocus, isTrue);
      expect(gl.selectedPosition, 0);
      await gl.press(LogicalKeyboardKey.arrowDown);
      expect(gl.selectedPosition, 1);

      await form.openPanel('related');
      final button = form.panels.relatedBasedOn;
      expect(button.hasFocus, isTrue);
      await button.press(LogicalKeyboardKey.enter);
      await button.press(LogicalKeyboardKey.arrowDown);
      await button.press(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('doc.new')['basedOn'], invoiceId);
    });

    testWidgets('alone and without kinds «на підставі»: the text only', (
      tester,
    ) async {
      final rpc = _rpc()
        ..onValue('links.get', alone)
        ..onValue('doc.basedOnOption.list', <JsonMap>[]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final panels = app.documentForm.panels;
      await panels.showRelated();
      expect(panels.note('no-related'), isShown);
      expect(panels.relatedBasedOn.exists, isFalse);
    });
  });

  // Links of every kind from the fields of the documents, as the server's
  // contract defines its response. The numbers are the server's; the client
  // counts nothing.
  group("«Пов'язані документи»: kinds, groups, repeats", () {
    JsonMap doc(
      String id,
      String typeLabel,
      String number,
      String date, {
      String status = 'POSTED',
      String total = '100.00',
      Map<String, Object?>? link,
      List<JsonMap> children = const [],
      Map<String, Object?> extra = const {},
    }) => {
      'id': id,
      'type': 'any.type',
      'typeLabel': typeLabel,
      'number': number,
      'date': date,
      'status': status,
      'deletionMark': false,
      'total': total,
      'counterparty': alphaId,
      r'counterparty$': 'ТОВ «Альфа»',
      'current': id == invoiceId,
      'link': ?link,
      'children': children,
      ...extra,
    };
    Map<String, Object?> link(
      String kind, {
      String? field,
      String? label,
      List<String> also = const [],
    }) => {'kind': kind, 'field': field, 'fieldLabel': label, 'also': also};

    const rp = 'Рахунок на оплату покупцю РП-000003 від 10.03.2026';
    const payments = 'Оплати (2)';
    const nb4 = 'Надходження на банківський рахунок НБ-000004 від 12.03.2026';
    const pk7 = 'Прибутковий касовий ордер ПК-000007 від 14.03.2026';
    const basedOn = 'Введено на підставі (1)';
    const sale = 'Реалізація товарів і послуг РН-000012 від 15.03.2026';
    const taxDocs = 'Податкові документи (1)';
    const pn = 'Податкова накладна ПН-000005 від 15.03.2026';
    const rk = 'Розрахунок коригування РК-000001 від 20.03.2026';
    const bySettlement = 'За розрахунками (1)';
    const nb10 = 'Надходження на банківський рахунок НБ-000010 від 25.03.2026';

    // The invoice was paid twice, 500,00 «на підставі» with its field «Рахунок
    // на оплату» and 400,00 by the field alone: «оплачено 900,00 з 1 200,00»
    // (InvoicePayments). Under it is the form's sale, whose ПН is corrected by
    // an РК, and a bank receipt with no link closed 1 440,00 of the sale by the
    // order of settlement.
    final forest = <String, Object?>{
      'roots': [
        doc(
          'rp-3',
          'Рахунок на оплату покупцю',
          'РП-000003',
          '2026-03-10',
          total: '1200.00',
          extra: {
            'payment': {'paid': '900.00', 'total': '1200.00'},
          },
          children: [
            doc(
              'nb-4',
              'Надходження на банківський рахунок',
              'НБ-000004',
              '2026-03-12',
              total: '500.00',
              link: link(
                'PAYS',
                field: 'invoice',
                label: 'Рахунок на оплату',
                also: ['BASED_ON'],
              ),
            ),
            doc(
              'pk-7',
              'Прибутковий касовий ордер',
              'ПК-000007',
              '2026-03-14',
              total: '400.00',
              link: link('PAYS', field: 'invoice', label: 'Рахунок на оплату'),
            ),
            doc(
              invoiceId,
              'Реалізація товарів і послуг',
              'РН-000012',
              '2026-03-15',
              total: '1440.00',
              link: link('BASED_ON'),
              children: [
                doc(
                  'pn-5',
                  'Податкова накладна',
                  'ПН-000005',
                  '2026-03-15',
                  total: '1440.00',
                  link: link(
                    'TAX_DOCUMENT',
                    field: 'firstEvent',
                    label: 'Документ першої події',
                    also: ['BASED_ON'],
                  ),
                  children: [
                    doc(
                      'rk-1',
                      'Розрахунок коригування',
                      'РК-000001',
                      '2026-03-20',
                      total: '-240.00',
                      link: link('CORRECTS', field: 'taxInvoice'),
                    ),
                  ],
                ),
                doc(
                  'nb-10',
                  'Надходження на банківський рахунок',
                  'НБ-000010',
                  '2026-03-25',
                  total: '2000.00',
                  extra: {
                    'settlement': {'amount': '1440.00'},
                  },
                ),
              ],
            ),
          ],
        ),
      ],
    };

    testWidgets('the links of every kind: a group a kind under a document '
        'with two kinds or more, the kind and the field in the row, «оплачено '
        'X з Y», «за розрахунками» with its mark', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc()..onValue('links.get', forest),
        location: '/documents/$invoiceId',
        // All eleven rows of the tree are in sight.
        window: const Size(1600, 1400),
      );
      final panels = app.documentForm.panels;
      await panels.showRelated();
      final tree = panels.relatedTree;
      expect(tree.rows, [
        rp,
        payments,
        nb4,
        pk7,
        basedOn,
        sale,
        taxDocs,
        pn,
        rk,
        bySettlement,
        nb10,
      ]);
      expect(tree.depths, [0, 1, 2, 2, 1, 2, 3, 4, 5, 3, 4]);
      expect(tree.table.columns, [
        'Документ',
        "Зв'язок",
        'Контрагент',
        'Сума',
        'Стан',
      ]);
      // The form's document has the cursor and is in bold.
      expect(tree.current, sale);
      expect(tree.isBold(sale), isTrue);
      expect(tree.isBold(payments), isTrue);

      expect(tree.cell(rp, "Зв'язок"), '');
      expect(
        tree.cell(rp, 'Сума'),
        'оплачено ${Fmt.amount('900.00')} з ${Fmt.amount('1200.00')}',
      );
      expect(tree.cell(nb4, "Зв'язок"), 'оплачує');
      expect(tree.cell(pk7, "Зв'язок"), 'оплачує');
      expect(tree.cell(pk7, 'Сума'), Fmt.amount('400.00'));
      expect(tree.cell(sale, "Зв'язок"), 'на підставі');
      expect(tree.cell(pn, "Зв'язок"), 'податковий документ до');
      expect(tree.cell(rk, "Зв'язок"), 'коригує');
      expect(tree.cell(rk, 'Сума'), Fmt.amount('-240.00'));
      // A group row shows only its kind and count.
      expect(tree.cell(payments, 'Сума'), '');
      expect(tree.cell(payments, 'Стан'), '');
      // The tooltip shows the field and the other kinds of the pair.
      expect(
        app.screen,
        showsTooltip('Поле «Рахунок на оплату»\nТакож: на підставі'),
      );
      // The row shows the amount it closed and a mark that it is counted. The
      // table builds only the rows it shows, so the row is brought into view
      // first.
      await tree.focus();
      await tree.press(LogicalKeyboardKey.end);
      expect(tree.current, nb10);
      expect(tree.cell(nb10, "Зв'язок"), 'за розрахунками');
      expect(tree.cell(nb10, 'Сума'), 'закрито ${Fmt.amount('1440.00')}');
      expect(app.screen, showsTooltip(RelatedView.bySettlementHint));
      expect(
        app.screen,
        showsTooltip('Сума документа: ${Fmt.amount('2000.00')}'),
      );
    });

    testWidgets('without a mouse: Enter on a group closes and opens it, a '
        'digit goes to the document of that number, Enter opens it', (
      tester,
    ) async {
      final rpc = _rpc()
        ..onValue('links.get', forest)
        ..on('doc.get', (p) => invoiceJson(id: p['id']! as String));
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.openPanel('related');
      final tree = form.panels.relatedTree;
      expect(tree.hasFocus, isTrue);
      expect(tree.current, sale);

      await tree.press(LogicalKeyboardKey.home);
      await tree.press(LogicalKeyboardKey.arrowDown);
      expect(tree.current, payments);
      await tree.press(LogicalKeyboardKey.enter);
      expect(tree.rows, [
        rp,
        payments,
        basedOn,
        sale,
        taxDocs,
        pn,
        rk,
        bySettlement,
        nb10,
      ]);
      expect(app.location, '/documents/$invoiceId');
      await tree.press(LogicalKeyboardKey.enter);
      expect(tree.shows(nb4), isTrue);

      // «7» finds ПК-000007; «7» again after a pause is a new search, while the
      // same query typed at once is one search: «000007».
      await tree.typeKeys('000007');
      expect(tree.current, pk7);
      await tree.press(LogicalKeyboardKey.enter);
      expect(app.location, '/documents/pk-7');
      await app.documentForm.close();
      final back = app.documentForm.panels.relatedTree;
      expect(back.current, pk7);
      expect(back.hasFocus, isTrue);
    });

    testWidgets('Ins on a row: «Створити на підставі…» of its document — '
        'the kinds of the server for another document, its new document '
        'opens; on the row of the form — the kinds of «⋮»', (tester) async {
      final rpc = _rpc()
        ..onValue('links.get', forest)
        ..on(
          'doc.basedOnOption.list',
          (p) => p['id'] == 'rp-3'
              ? [
                  {
                    'type': 'cash.bank_receipt',
                    'label': 'Надходження на банківський рахунок',
                    'available': true,
                    'needsPost': false,
                  },
                  {
                    'type': 'trade.sales_invoice',
                    'label': 'Реалізація товарів і послуг',
                    'available': false,
                    'reason': 'Рахунок уже відвантажено',
                  },
                ]
              : [
                  {
                    'type': 'vat.tax_invoice',
                    'label': 'Податкова накладна',
                    'available': true,
                    'needsPost': false,
                  },
                ],
        )
        ..onValue('doc.new', {
          'type': 'cash.bank_receipt',
          'org': orgId,
          'date': '2026-03-20',
          'status': 'DRAFT',
          'header': {'counterparty': alphaId, r'counterparty$': 'ТОВ «Альфа»'},
          'tables': <String, Object?>{},
          'totals': <String, Object?>{},
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.openPanel('related');
      final panels = form.panels;

      // On the row of the form itself, the menu offers the kinds of «⋮» (the
      // flow of the form).
      expect(panels.relatedTree.current, sale);
      final own = await panels.insertOnRelated();
      expect(own.labels, ['Податкова накладна']);
      expect(
        rpc.paramsOf('doc.basedOnOption.list'),
        isNot(contains(equals({'id': 'rp-3'}))),
      );
      await panels.relatedTree.press(LogicalKeyboardKey.escape);
      expect(app.location, '/documents/$invoiceId');

      // On the invoice above it, the menu offers the kinds that the server
      // gives for that invoice.
      await panels.relatedTree.press(LogicalKeyboardKey.home);
      expect(panels.relatedTree.current, rp);
      final menu = await panels.insertOnRelated();
      expect(rpc.lastParams('doc.basedOnOption.list'), {'id': 'rp-3'});
      expect(menu.labels, [
        'Надходження на банківський рахунок',
        startsWith('Реалізація товарів і послуг'),
      ]);
      await menu.choose(const Key('based-on-cash.bank_receipt'));
      expect(app.location, '/documents/new/cash.bank_receipt?basedOn=rp-3');
      expect(rpc.lastParams('doc.new')['basedOn'], 'rp-3');
    });

    testWidgets('a document under two documents: under each, the second '
        'show muted with «↑ показано вище» and no children; Enter on it '
        'goes to the first show', (tester) async {
      // A consolidated ПН of two sales (CONSOLIDATES): the trees of both.
      const sale11 = 'Реалізація товарів і послуг РН-000011 від 14.03.2026';
      const pn20 = 'Податкова накладна ПН-000020 від 31.03.2026';
      JsonMap pn({bool repeat = false}) => doc(
        'pn-20',
        'Податкова накладна',
        'ПН-000020',
        '2026-03-31',
        link: link('CONSOLIDATES', field: 'sourceDocuments'),
        extra: {if (repeat) 'repeatOf': 'pn-20'},
        children: [
          if (!repeat)
            doc(
              'rk-2',
              'Розрахунок коригування',
              'РК-000002',
              '2026-04-02',
              link: link('CORRECTS'),
            ),
        ],
      );
      final twice = <String, Object?>{
        'roots': [
          doc(
            'rn-11',
            'Реалізація товарів і послуг',
            'РН-000011',
            '2026-03-14',
            children: [pn()],
          ),
          doc(
            invoiceId,
            'Реалізація товарів і послуг',
            'РН-000012',
            '2026-03-15',
            children: [pn(repeat: true)],
          ),
        ],
      };
      final app = await pumpApp(
        tester,
        _rpc()..onValue('links.get', twice),
        location: '/documents/$invoiceId',
      );
      final form = app.documentForm;
      await form.openPanel('related');
      final tree = form.panels.relatedTree;
      expect(tree.rows, [
        sale11,
        pn20,
        'Розрахунок коригування РК-000002 від 02.04.2026',
        sale,
        pn20,
      ]);
      expect(tree.current, sale);
      await tree.press(LogicalKeyboardKey.arrowDown);
      expect(tree.cursor, 4);
      expect(tree.table.textAt(4, 'Стан'), '↑ показано вище');
      expect(tree.table.textAt(4, "Зв'язок"), 'зведена з');
      await tree.press(LogicalKeyboardKey.enter);
      expect(tree.cursor, 1);
      expect(app.location, '/documents/$invoiceId');
    });

    testWidgets('«ще N…»: a group the server cut; Enter brings the next '
        'documents after the shown ones, the cursor on the first of them', (
      tester,
    ) async {
      JsonMap pay(int n) => doc(
        'nb-$n',
        'Надходження на банківський рахунок',
        'НБ-00000$n',
        '2026-03-2$n',
        link: link('PAYS', field: 'invoice', label: 'Рахунок на оплату'),
      );
      final cut = <String, Object?>{
        'roots': [
          doc(
            invoiceId,
            'Реалізація товарів і послуг',
            'РН-000012',
            '2026-03-15',
            extra: {
              'more': [
                {'kind': 'PAYS', 'count': 3},
              ],
            },
            children: [pay(1), pay(2)],
          ),
        ],
      };
      final rpc = _rpc()
        ..onValue('links.get', cut)
        ..onValue('links.group.list', {
          'children': [pay(3), pay(4)],
          'more': 1,
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.openPanel('related');
      final tree = form.panels.relatedTree;
      String line(int n) =>
          'Надходження на банківський рахунок НБ-00000$n від 2$n.03.2026';
      expect(tree.rows, [sale, line(1), line(2), 'ще 3…']);
      await tree.press(LogicalKeyboardKey.end);
      await tree.press(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('links.group.list'), {
        'id': invoiceId,
        'node': invoiceId,
        'kind': 'PAYS',
        'offset': 2,
      });
      expect(tree.rows, [sale, line(1), line(2), line(3), line(4), 'ще 1…']);
      expect(tree.current, line(3));
      expect(tree.hasFocus, isTrue);
    });

    // A type that is never posted: the sales invoice of the fixtures with
    // `postable: false`.
    FakeRpc unposted() {
      final rpc = _rpc(status: 'DRAFT')..onValue('links.get', forest);
      final types = rpc.handlerOf('meta.documentTypes')!;
      return rpc..on('meta.documentTypes', (p) async {
        final all = await types(p);
        return [
          for (final t in all! as List<Object?>)
            if ((t! as Map)['code'] == 'trade.sales_invoice')
              {...(t as Map<String, Object?>), 'postable': false}
            else
              t,
        ];
      });
    }

    for (final window in _windows) {
      testWidgets('${window.width.toInt()}×${window.height.toInt()}, a type '
          'that is never posted: the panel of its own divider shows at least '
          'five rows of the tree (a draft of a posted type keeps the low one '
          'of PW-08)', (tester) async {
        final app = await pumpApp(
          tester,
          unposted(),
          location: '/documents/$invoiceId',
          window: window,
        );
        final form = app.documentForm;
        expect(form.split.id, docFormUnpostedSplitId);
        await form.openPanel('related');
        final tree = form.panels.relatedTree;
        expect(tree.hasFocus, isTrue);
        expect(
          tree.rowsInView,
          greaterThanOrEqualTo(5),
          reason: 'рядків дерева: ${tree.rowsInView}',
        );
      });
    }

    testWidgets('the window resized live, 1280×700 → 2560×1440 → 1440×900: '
        'the tree takes the room at once, nothing of the amounts, links and '
        'states is cut, the keyboard stays in the tree', (tester) async {
      final app = await pumpApp(
        tester,
        unposted(),
        location: '/documents/$invoiceId',
        window: const Size(1280, 700),
      );
      final form = app.documentForm;
      await form.openPanel('related');
      final tree = form.panels.relatedTree;
      final small = tree.rowsInView;
      List<String> cut() => [
        for (final c in tree.clippedTexts())
          if (const ['/total', '/link', '/status'].any(c.place.endsWith))
            '${c.place}: ${c.text}',
      ];
      tester.view.physicalSize = const Size(2560, 1440);
      await tree.settle();
      expect(tree.rowsInView, greaterThan(small));
      expect(cut(), isEmpty);
      expect(tree.hasFocus, isTrue);
      tester.view.physicalSize = const Size(1440, 900);
      await tree.settle();
      expect(tree.rowsInView, greaterThanOrEqualTo(5));
      expect(cut(), isEmpty);
      expect(tree.hasFocus, isTrue);
    });

    for (final window in _windows) {
      testWidgets('${window.width.toInt()}×${window.height.toInt()}: no '
          'amount, link or state of the tree is cut', (tester) async {
        // The widest amounts: «оплачено 1 200 000,00 з 1 200 000,00».
        final wide = jsonDecode(
          jsonEncode(forest)
              .replaceAll('"900.00"', '"1200000.00"')
              .replaceAll('"1200.00"', '"1200000.00"')
              .replaceAll('"1440.00"', '"1440000.00"'),
        ) as Map<String, Object?>;
        final app = await pumpApp(
          tester,
          _rpc()..onValue('links.get', wide),
          location: '/documents/$invoiceId',
          window: window,
        );
        final panels = app.documentForm.panels;
        await panels.showRelated();
        final tree = panels.relatedTree;
        expect(
          tree.cell(rp, 'Сума'),
          'оплачено ${Fmt.amount('1200000.00')} з '
          '${Fmt.amount('1200000.00')}',
        );
        // The document and the party may end with «…» (the tooltip shows them
        // in full), as in every table; the amount, the link and the state may
        // not («без обрізаних сум»).
        final cut = [
          for (final c in tree.clippedTexts())
            if (const ['/total', '/link', '/status'].any(c.place.endsWith))
              '${c.place}: ${c.text}',
        ];
        expect(cut, isEmpty);
      });
    }
  });
}
