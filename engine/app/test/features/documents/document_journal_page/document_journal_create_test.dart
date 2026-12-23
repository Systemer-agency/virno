import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/features/documents/document_journal_page/create_type_dialog/create_type_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// «Створити (Ins)» in the journal of all types must not be a flat list of
/// about 40 types that includes production documents for a trade organization
/// with production switched off: the types are grouped by section and found by
/// type-ahead search, and those of hidden sections are left out.
final _types = <JsonMap>[
  ...documentTypes,
  {
    'code': 'vat.tax_invoice',
    'label': 'Податкова накладна',
    'labelPlural': 'Податкові накладні',
    'module': 'vat',
    'numberPrefix': 'ПН',
  },
  {
    'code': 'production_report',
    'label': 'Звіт виробництва за зміну',
    'labelPlural': 'Звіти виробництва за зміну',
    'module': 'production',
  },
  {
    'code': 'month_closing',
    'label': 'Закриття місяця',
    'labelPlural': 'Закриття місяця',
    'module': 'closing',
    'system': true,
  },
];

JsonMap _doc(String code, {bool visible = true, bool create = true}) => {
  'kind': 'DOCUMENT',
  'code': code,
  'label': code,
  'create': create,
  'visible': visible,
};

/// `meta.sections` in the «Показати всі розділи» mode: production is not
/// used by the organization (greyed out, `visible: false`).
final _sections = <JsonMap>[
  {
    'code': 'sales',
    'label': 'Продаж',
    'order': 2,
    'groups': [
      {
        'code': 'docs',
        'label': 'Документи',
        'items': [_doc('trade.sales_invoice'), _doc('vat.tax_invoice')],
      },
    ],
  },
  {
    'code': 'cash',
    'label': 'Банк і каса',
    'order': 3,
    'groups': [
      {
        'code': 'docs',
        'label': 'Документи',
        'items': [_doc('cash.bank_receipt')],
      },
    ],
  },
  {
    'code': 'vat',
    'label': 'ПДВ',
    'order': 4,
    'groups': [
      {
        'code': 'docs',
        'label': 'Документи',
        'items': [_doc('vat.tax_invoice')],
      },
    ],
  },
  {
    'code': 'production',
    'label': 'Виробництво',
    'order': 5,
    'visible': false,
    'hiddenHint': 'Виробництво вимкнено в профілі організації',
    'groups': [
      {
        'code': 'docs',
        'label': 'Документи',
        'items': [_doc('production_report', visible: false)],
      },
    ],
  },
  {
    'code': 'closing',
    'label': 'Закриття періоду',
    'order': 6,
    'groups': [
      {
        'code': 'docs',
        'label': 'Документи',
        'items': [_doc('month_closing')],
      },
    ],
  },
];

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.documentTypes', _types)
  ..onValue('meta.sections', _sections)
  ..onValue('doc.list', {'items': <Object?>[], 'total': 0})
  ..onValue('doc.new', invoiceJson(id: null));

/// «пн» must not highlight «Поліпшення необоротних активів» (ПНА-, section «ОЗ
/// і НМА», earlier in the menu) instead of «Податкова накладна» (ПН-), or Enter
/// would create the wrong document; «Вхідна податкова накладна» (ВПН-) is found
/// too. The labels and prefixes are the backend's (mod-assets, mod-vat,
/// mod-trade).
final _rankTypes = <JsonMap>[
  {
    'code': 'assets.improvement',
    'label': 'Поліпшення (модернізація) необоротних активів',
    'labelPlural': 'Поліпшення (модернізація) необоротних активів',
    'module': 'assets',
    'numberPrefix': 'ПНА-',
  },
  {
    'code': 'trade.sales_invoice',
    'label': 'Видаткова накладна',
    'labelPlural': 'Видаткові накладні',
    'module': 'trade',
    'numberPrefix': 'РН-',
  },
  {
    'code': 'vat.tax_invoice',
    'label': 'Податкова накладна',
    'labelPlural': 'Податкові накладні',
    'module': 'vat',
    'numberPrefix': 'ПН-',
  },
  {
    'code': 'vat.incoming_tax_invoice',
    'label': 'Вхідна податкова накладна',
    'labelPlural': 'Вхідні податкові накладні',
    'module': 'vat',
    'numberPrefix': 'ВПН-',
  },
];

JsonMap _section(String code, String label, int order, List<String> docs) => {
  'code': code,
  'label': label,
  'order': order,
  'groups': [
    {
      'code': 'docs',
      'label': 'Документи',
      'items': [for (final d in docs) _doc(d)],
    },
  ],
};

final _rankSections = <JsonMap>[
  _section('assets', 'ОЗ і НМА', 1, ['assets.improvement']),
  _section('sales', 'Продаж', 2, ['trade.sales_invoice']),
  _section('vat', 'ПДВ', 3, ['vat.tax_invoice', 'vat.incoming_tax_invoice']),
];

FakeRpc _rankRpc() => standardRpc()
  ..onValue('meta.documentTypes', [...documentTypes, ..._rankTypes])
  ..onValue('meta.sections', _rankSections)
  ..onValue('doc.list', {'items': <Object?>[], 'total': 0})
  ..onValue('doc.new', invoiceJson(id: null));

void main() {
  final types = [for (final t in _types) DocumentTypeMeta.fromJson(t)];
  final sections = [for (final s in _sections) SectionInfo.fromJson(s)];

  test('types are grouped by the visible sections, each type once; hidden '
      'and service types are left out', () {
    final groups = createTypeGroups(types, sections);
    expect([for (final g in groups) g.label], ['Продаж', 'Банк і каса']);
    expect(
      [
        for (final g in groups) [for (final t in g.types) t.code],
      ],
      [
        ['trade.sales_invoice', 'vat.tax_invoice'],
        ['cash.bank_receipt'],
      ],
    );
  });

  // The menu item has `create: false` when the user may not create the type, so
  // «Створити» in «Усі документи» does not offer it.
  test('a type the user may not create is not offered', () {
    final narrow = [
      SectionInfo.fromJson(
        _section('sales', 'Продаж', 2, ['trade.sales_invoice']),
      ),
      SectionInfo.fromJson({
        'code': 'cash',
        'label': 'Банк і каса',
        'order': 3,
        'groups': [
          {
            'code': 'docs',
            'label': 'Документи',
            'items': [_doc('cash.bank_receipt', create: false)],
          },
        ],
      }),
    ];
    final groups = createTypeGroups(types, narrow);
    expect([for (final g in groups) g.label], ['Продаж']);
    expect(groups.single.types.single.code, 'trade.sales_invoice');
  });

  test('without sections every editable type is offered', () {
    final groups = createTypeGroups(types, null);
    expect(groups, hasLength(1));
    expect(
      [for (final t in groups.single.types) t.code],
      [
        'trade.sales_invoice',
        'cash.bank_receipt',
        'vat.tax_invoice',
        'production_report',
      ],
    );
  });

  test('search matches every word of the name or the number prefix', () {
    final tax = types.firstWhere((t) => t.code == 'vat.tax_invoice');
    final sales = types.firstWhere((t) => t.code == 'trade.sales_invoice');
    expect(matchesCreateType(tax, ''), isTrue);
    expect(matchesCreateType(tax, 'накл'), isTrue);
    expect(matchesCreateType(tax, 'ПОДАТК накл'), isTrue);
    expect(matchesCreateType(tax, 'пн'), isTrue);
    expect(matchesCreateType(tax, 'реаліз'), isFalse);
    expect(matchesCreateType(sales, 'товарів реал'), isTrue);
  });

  testWidgets('«Створити» groups the types by section and hides the types '
      'of sections switched off in the profile', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    await app.journal.createButton.tap();
    final dialog = app.journal.createTypeDialog;
    // The keyed dialog is `CreateTypeDialog` itself.
    expect(app.screen.first(CreateTypeDialogHarness.kind), isShown);
    expect(dialog.title, 'Вид документа');
    expect(app.screen, showsText('Вид документа', times: null));
    expect(dialog.searchField, isShown);
    expect(dialog, showsText('Продаж'));
    expect(dialog, showsText('Банк і каса'));
    expect(dialog, hidesText('ПДВ'));
    expect(dialog.entry('trade.sales_invoice'), isShown);
    expect(dialog.entry('vat.tax_invoice'), isShown);
    expect(dialog.entry('cash.bank_receipt'), isShown);
    expect(dialog.entry('production_report'), isNotShown);
    expect(dialog.entry('month_closing'), isNotShown);
  });

  testWidgets('the journal of a service type (Закриття місяця): «Створити» '
      'is unavailable and Ins says why (w3-verify: it led to an error page)', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents?type=month_closing',
    );
    expect(app.journal.createButton.isEnabled, isFalse);
    await app.journal.keys.insertRow();
    expect(
      app.screen,
      showsText('Документ «Закриття місяця» створюється автоматично'),
    );
    expect(app.location, '/documents?type=month_closing');
  });

  testWidgets('typing filters the types; Enter creates the first match', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    await app.journal.keys.insertRow();
    final dialog = app.journal.createTypeDialog;
    // The search has the focus: typing goes straight into it.
    expect(dialog.searchField.hasFocus, isTrue);
    await dialog.search('на');
    expect(dialog.entry('cash.bank_receipt'), isShown);
    expect(dialog.entry('vat.tax_invoice'), isShown);
    expect(dialog.entry('trade.sales_invoice'), isNotShown);
    await dialog.search('надходж');
    expect(dialog.entry('vat.tax_invoice'), isNotShown);
    await dialog.searchField.commit();
    expect(app.location, '/documents/new/cash.bank_receipt');
  });

  testWidgets('↓ / ↑ move the highlight, Enter creates it', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    await app.journal.createButton.tap();
    final dialog = app.journal.createTypeDialog;
    final keys = dialog.keys;
    await keys.send(LogicalKeyboardKey.arrowDown);
    await keys.send(LogicalKeyboardKey.arrowDown);
    await keys.send(LogicalKeyboardKey.arrowDown);
    await keys.send(LogicalKeyboardKey.arrowUp);
    await dialog.settle();
    // sales_invoice → tax_invoice → bank_receipt (stays last) → tax_invoice.
    await dialog.searchField.commit();
    expect(app.location, '/documents/new/vat.tax_invoice');
  });

  testWidgets('nothing found is said; Enter keeps the dialog, Esc closes it', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    await app.journal.createButton.tap();
    final dialog = app.journal.createTypeDialog;
    await dialog.search('амортизація');
    expect(app.screen, showsText('Немає виду документа «амортизація»'));
    await dialog.searchField.commit();
    // Enter with nothing found keeps the dialog open.
    expect(dialog, isShown);
    await dialog.keys.escape();
    expect(dialog, isNotShown);
    expect(app.location, '/documents');
  });

  group('fix3: the best match is highlighted, not the first in menu order', () {
    final rank = {
      for (final t in _rankTypes)
        t['code']! as String: DocumentTypeMeta.fromJson(t),
    };
    int? r(String code, String q) => createTypeRank(rank[code]!, q);

    test('number prefix outranks the initials, the initials outrank words', () {
      // «пн»: ПН- is the prefix, and also the initials of «Податкова накладна».
      expect(r('vat.tax_invoice', 'пн'), 0);
      expect(r('assets.improvement', 'пн'), 2); // ПНА- starts with «пн»
      expect(r('vat.incoming_tax_invoice', 'пн'), 4); // ВПН- contains «пн»
      expect(r('trade.sales_invoice', 'пн'), isNull);
      // Case, a trailing dash and spaces do not matter.
      expect(r('vat.tax_invoice', ' ПН- '), 0);
      expect(r('vat.incoming_tax_invoice', 'впн'), 0);
      expect(r('assets.improvement', 'пна'), 0);
      expect(r('trade.sales_invoice', 'рн'), 0);
      // Initials without a matching prefix.
      expect(r('trade.sales_invoice', 'вн'), 1);
      expect(r('assets.improvement', 'пм'), 3); // «Поліпшення (модернізація)…»
      // Words: the start of a word beats a part of it.
      expect(r('vat.tax_invoice', 'накл'), 6);
      expect(r('vat.tax_invoice', 'кладн'), 7);
      expect(r('vat.tax_invoice', 'реаліз'), isNull);
    });

    test('the best rank wins, equal ranks keep the menu order', () {
      final flat = [
        for (final g in createTypeGroups(
          [for (final t in _rankTypes) DocumentTypeMeta.fromJson(t)],
          [for (final s in _rankSections) SectionInfo.fromJson(s)],
        ))
          ...g.types,
      ];
      // As the dialog does: the matches in menu order, then the best one.
      String best(String q) {
        final matches = [
          for (final t in flat)
            if (matchesCreateType(t, q)) t,
        ];
        return matches[bestCreateTypeIndex(matches, q)].code;
      }

      expect(flat.first.code, 'assets.improvement');
      expect(best('пн'), 'vat.tax_invoice');
      expect(best('пна'), 'assets.improvement');
      expect(best('впн'), 'vat.incoming_tax_invoice');
      expect(best('рн'), 'trade.sales_invoice');
      expect(best('накладна'), 'trade.sales_invoice'); // all rank 6: menu order
      expect(bestCreateTypeIndex(flat, ''), 0);
    });

    testWidgets('«пн» highlights «Податкова накладна», Enter creates it', (
      tester,
    ) async {
      final app = await pumpApp(tester, _rankRpc(), location: '/documents');
      await app.journal.keys.insertRow();
      final dialog = app.journal.createTypeDialog;
      await dialog.search('пн');
      // All three matches are offered, in menu order.
      expect(dialog.entry('assets.improvement'), isShown);
      expect(dialog.entry('vat.tax_invoice'), isShown);
      expect(dialog.entry('vat.incoming_tax_invoice'), isShown);
      expect(dialog.entry('trade.sales_invoice'), isNotShown);
      expect(
        dialog.entry('assets.improvement').rect.top,
        lessThan(dialog.entry('vat.tax_invoice').rect.top),
      );
      // …but the highlight is on the exact prefix match.
      expect(dialog.entry('vat.tax_invoice').isHighlighted, isTrue);
      expect(dialog.entry('assets.improvement').isHighlighted, isFalse);
      await dialog.searchField.commit();
      expect(app.location, '/documents/new/vat.tax_invoice');
    });

    testWidgets('«впн» creates the incoming tax invoice; ↓ moves on from '
        'the best match', (tester) async {
      final app = await pumpApp(tester, _rankRpc(), location: '/documents');
      await app.journal.keys.insertRow();
      final dialog = app.journal.createTypeDialog;
      await dialog.search('пн');
      // tax_invoice (highlighted) → incoming_tax_invoice.
      await dialog.keys.arrowDown();
      expect(dialog.entry('vat.incoming_tax_invoice').isHighlighted, isTrue);
      await dialog.search('впн');
      await dialog.searchField.commit();
      expect(app.location, '/documents/new/vat.incoming_tax_invoice');
    });
  });
}
