// The command palette (Ctrl+K): search over sections, reports, settings and
// «Створити: …» of the document kinds.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/search_text.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/app_shell/command_palette/command_palette.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_help.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets('Esc closes the palette and keeps the page', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    final before = app.location;
    final CommandPaletteDialogHarness palette = await app.shell.openPalette();
    expect(palette, isShown);
    await palette.close();
    expect(app.shell.palette, isNotShown);
    expect(app.location, before);
  });

  testWidgets('Ctrl+K palette filters commands and navigates with Enter', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    expect(palette.query, isShown);

    await palette.search('картка');
    expect(app.screen, showsText('Звіт: Картка рахунку'));
    expect(app.screen, hidesText('Звіт: Оборотно-сальдова відомість'));
    await palette.runSelected();
    expect(app.location, '/reports/account_card');
  });

  testWidgets('Ctrl+K «тема» opens the colour theme switch', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    await palette.search('тема');
    expect(palette, showsText('Тема оформлення'));
    await palette.runSelected();
    expect(app.location, '/settings?tab=interface');
  });

  // The dark theme is «Вечірня»; both that name and its former name «Вечорниці»
  // find the theme switch.
  for (final name in ['вечірня', 'вечорниці']) {
    testWidgets('Ctrl+K «$name» opens the colour theme switch', (tester) async {
      final app = await pumpApp(tester, standardRpc());
      final palette = await app.shell.openPalette();
      await palette.search(name);
      expect(palette, showsText('Тема оформлення'));
      await palette.runSelected();
      expect(app.location, '/settings?tab=interface');
    });
  }

  // «заборон» found only the help page.
  testWidgets('Ctrl+K «заборон» opens the period lock date settings', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    await palette.search('заборон');
    expect(palette, showsText('Дата заборони змін'));
    await palette.runSelected();
    expect(app.location, '/settings?tab=accounting');
  });

  // «курс» found only the help page.
  testWidgets('Ctrl+K «курс» opens the exchange rates', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    await palette.search('курс');
    expect(palette, showsText('Курси валют'));
    await palette.runSelected();
    expect(app.location, '/settings?tab=rates');
  });

  testWidgets('Ctrl+K «API» opens «Опис API», offered once', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    await palette.search('опис api');
    expect(palette, showsText('Опис API'));
    await palette.runSelected();
    expect(app.location, '/api-docs');
  });

  // The screens of processors come from the registry.
  testWidgets('Ctrl+K opens the screen of a module processor', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    await palette.search('сеа пдв');
    expect(palette, showsText('Обробка: СЕА ПДВ'));
    await palette.runSelected();
    expect(app.location, '/vat?tab=sea');
  });

  // A processor whose page a module draws (processorScreen) opens that page, as
  // its item on the section page does, not the generic form of its method.
  testWidgets('Ctrl+K opens the page a module draws for its processor', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    await palette.search('попередній перегляд амортизації');
    expect(palette, showsText('Обробка: Попередній перегляд амортизації'));
    await palette.runSelected();
    expect(app.location, '/assets/depreciation');
  });

  testWidgets('Ctrl+K in a build without the module does not offer its '
      'screen', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      modules: [
        for (final m in clientModules)
          if (m.code != 'statements') m,
      ],
    );
    final palette = await app.shell.openPalette();
    await palette.search('комплект і затвердження');
    // The processor has no method: without the screen it opens nowhere.
    expect(
      palette,
      hidesText('Обробка: Фінансова звітність: комплект і затвердження'),
    );
  });

  testWidgets('palette offers creating documents from metadata', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc()..onValue('doc.new', invoiceJson(id: null)),
    );
    await app.shell.paletteButton.tap();
    final palette = app.shell.palette;
    await palette.search('створити реалізація');
    expect(palette, showsText('Створити: Реалізація товарів і послуг'));
    await palette.run('Створити: Реалізація товарів і послуг');
    expect(app.location, '/documents/new/trade.sales_invoice');
  });

  // What the user may not view is not in Ctrl+K either: the server's menu
  // (`meta.sections {all: true}`) decides, not the program's schema. «Створити»
  // appears only where the menu item says `create: true`.
  testWidgets('Ctrl+K offers only what the menu of the user has', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('meta.sections', [
        {
          'code': 'cash',
          'label': 'Банк і каса',
          'order': 10,
          'groups': [
            {
              'code': 'documents',
              'label': 'Документи',
              'items': [
                {
                  'kind': 'DOCUMENT',
                  'code': 'cash.bank_receipt',
                  'label': 'Надходження на рахунок',
                  'create': false,
                },
              ],
            },
          ],
        },
      ]);
    final app = await pumpApp(tester, rpc);
    final palette = await app.shell.openPalette();
    await palette.search('реалізація');
    expect(palette, hidesText('Створити: Реалізація товарів і послуг'));
    expect(palette, hidesText('Журнал: Реалізація товарів і послуг'));
    await palette.search('картка');
    expect(palette, hidesText('Звіт: Картка рахунку'));
    await palette.search('надходження');
    expect(palette, showsTextContaining('Журнал: Надходження'));
    expect(palette, hidesTextContaining('Створити: Надходження'));
  });

  // Ctrl+K does not offer what does not apply to the organization either, that
  // is, an item with `visible: false` in `meta.sections {org, all: true}` (the
  // tax invoice of a non-payer), although the user may view it.
  testWidgets('Ctrl+K does not offer what does not apply to the organization', (
    tester,
  ) async {
    Map<String, Object> doc(String code, String label, {required bool on}) => {
      'kind': 'DOCUMENT',
      'code': code,
      'label': label,
      'create': true,
      'visible': on,
    };
    final rpc = standardRpc()
      ..onValue('meta.sections', [
        {
          'code': 'sales',
          'label': 'Продаж',
          'order': 10,
          'visible': true,
          'groups': [
            {
              'code': 'documents',
              'label': 'Документи',
              'items': [
                doc(
                  'trade.sales_invoice',
                  'Реалізація товарів і послуг',
                  on: false,
                ),
                doc('cash.bank_receipt', 'Надходження на рахунок', on: true),
              ],
            },
          ],
        },
      ]);
    final app = await pumpApp(tester, rpc);
    final palette = await app.shell.openPalette();
    await palette.search('реалізація');
    expect(palette, hidesText('Створити: Реалізація товарів і послуг'));
    expect(palette, hidesText('Журнал: Реалізація товарів і послуг'));
    await palette.search('надходження');
    expect(palette, showsTextContaining('Журнал: Надходження'));
  });

  // «Компʼютерне» (U+02BC) and «Комп’ютерне» (U+2019) must find a name written
  // with «'» (U+0027).
  testWidgets('Ctrl+K finds a name with any apostrophe: ʼ, ’ and \'', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('meta.catalogTypes', [
        ...catalogTypes,
        {
          'code': 'computer',
          'label': "Комп'ютер",
          'labelPlural': "Комп'ютерна техніка",
          'hierarchical': false,
          'orgScoped': false,
          'fields': <Object>[],
        },
      ]);
    // The menu places it (Ctrl+K offers what the menu of the user has).
    final sections = rpc.handlerOf('meta.sections')!;
    rpc.on(
      'meta.sections',
      (p) async => [
        ...asJsonList(await sections(p), 'meta.sections'),
        {
          'code': 'computers',
          'label': 'Техніка',
          'order': 99,
          'groups': [
            {
              'code': 'catalogs',
              'label': 'Довідники',
              'items': [
                {
                  'kind': 'CATALOG',
                  'code': 'computer',
                  'label': "Комп'ютерна техніка",
                },
              ],
            },
          ],
        },
      ],
    );
    final app = await pumpApp(tester, rpc);
    for (final typed in ['компʼютерна', 'Комп’ютерна', "комп'ютерна"]) {
      final palette = await app.shell.openPalette();
      await palette.search(typed);
      expect(
        palette.entries.first,
        contains("Довідник: Комп'ютерна техніка"),
        reason: typed,
      );
      await palette.close();
    }
  });

  // «Прийом» must find its phrase (BAS: «Прийом на роботу»).
  test('a word with a synonym finds its phrase; the prefix of the number '
      'finds the document kind', () {
    const synonyms = {'прийом': 'прийняття на роботу', 'пко': 'прибутковий'};
    const hire = PaletteCommand(
      label: 'Створити: Прийняття на роботу',
      category: 'Документ',
      location: '/documents/new/hr.hire',
      icon: Icons.note_add_outlined,
      keywords: 'новий hire ПР',
    );
    expect(hire.matches('Прийом'), isFalse, reason: 'without the synonyms');
    expect(hire.matches('Прийом', synonyms), isTrue);
    expect(hire.matches('прийом на роботу', synonyms), isTrue);
    const order = PaletteCommand(
      label: 'Журнал: Видаткові касові ордери',
      category: 'Документи',
      location: '/documents?type=cash_payment',
      icon: Icons.list_alt_outlined,
      keywords: 'cash_payment ВКО',
    );
    expect(order.matches('вко'), isTrue);
    expect(order.matches('прийом', synonyms), isFalse);
  });

  // Otherwise «облікова політика» ⏎ opens the wizard, whose hint mentions the
  // policy, because it is listed before the policy itself.
  test('the command named exactly as typed comes first, then the names '
      'that start with it, then the rest in their order', () {
    const wizard = PaletteCommand(
      label: 'Обробка: Нове підприємство (майстер)',
      category: 'Головне',
      location: '/setup',
      icon: Icons.play_circle_outline,
      keywords: 'main.setup Організація, облікова політика, рахунки й залишки',
    );
    const policy = PaletteCommand(
      label: 'Обробка: Облікова політика',
      category: 'Головне',
      location: '/settings?tab=accounting',
      icon: Icons.play_circle_outline,
      keywords: 'main.policy',
    );
    const lock = PaletteCommand(
      label: 'Дата заборони змін',
      category: 'Налаштування',
      location: '/settings?tab=accounting',
      icon: Icons.lock_clock_outlined,
      keywords: 'заборона змін закритий період облікова політика',
    );
    const help = PaletteCommand(
      label: 'Довідка: Облікова політика підприємства',
      category: 'Довідка',
      location: '/help/policy',
      icon: Icons.help_outline,
    );
    const all = [wizard, lock, help, policy];
    expect(searchPalette(all, 'облікова політика'), [
      policy,
      help,
      wizard,
      lock,
    ]);
    // Two names start with the word: they keep the order of the list.
    expect(searchPalette(all, 'Облікова'), [help, policy, wizard, lock]);
    // Nothing has that exact name, so the order of the list applies.
    expect(searchPalette(all, 'залишки'), [wizard]);
  });

  testWidgets(
    'Ctrl+K «поступлення» (BAS) finds «Надходження на банківський рахунок» by '
    'the synonyms of the help',
    (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        help: FakeHelpSource(const {}, {'поступлення': 'надходження'}),
      );
      final palette = await app.shell.openPalette();
      await palette.search('поступлення');
      expect(
        palette,
        showsText('Створити: Надходження на банківський рахунок'),
      );
    },
  );

  // «звітдос» matches the starts of words in «Звіт служби доставки»; the
  // matched parts are highlighted, so the user sees why the command is listed.
  group('the loose search of U18', () {
    const delivery = PaletteCommand(
      label: 'Створити: Звіт служби доставки',
      category: 'Документ',
      location: '/documents/new/retail.delivery_report',
      icon: Icons.note_add_outlined,
      keywords: 'новий retail.delivery_report ЗСД',
      aliases: ['ЗСД'],
    );
    const trial = PaletteCommand(
      label: 'Звіт: Оборотно-сальдова відомість',
      category: 'Звіт',
      location: '/reports/trial_balance',
      icon: Icons.table_chart_outlined,
      keywords: 'trial_balance',
    );
    const receipt = PaletteCommand(
      label: 'Створити: Прибутковий касовий ордер',
      category: 'Документ',
      location: '/documents/new/cash_receipt',
      icon: Icons.note_add_outlined,
      keywords: 'новий cash_receipt ПКО',
      aliases: ['ПКО'],
    );
    const course = PaletteCommand(
      label: 'Обробка: Перерахунок курсових оцінок',
      category: 'Банк і каса',
      location: '/processor/bank/revaluation',
      icon: Icons.play_circle_outline,
    );
    const reports = PaletteCommand(
      label: 'Розділ: Звіти',
      category: 'Розділ',
      location: '/section/reporting',
      icon: Icons.table_chart_outlined,
    );
    const all = [reports, course, receipt, trial, delivery];

    test('the starts of words: «звітдос», «осв»', () {
      expect(searchPalette(all, 'звітдос').first, delivery);
      expect(searchPalette(all, 'звітдос'), isNot(contains(trial)));
      expect(searchPalette(all, 'осв').first, trial);
      final (_, found) = searchPaletteMatches(all, 'звітдос').first;
      expect(found.rank, SearchRank.wordStarts);
      expect(
        [for (final (a, b) in found.ranges) delivery.label.substring(a, b)],
        ['Звіт', 'дос'],
      );
    });

    // A command with every word in its whole label («Звіт: …», with its kind)
    // ranks above what only the keywords match; the loose search keeps that
    // order.
    test('the words of the kind and the name together still come before '
        'the keywords', () {
      const closing = PaletteCommand(
        label: 'Обробка: Закриття місяця',
        category: 'Закриття періоду',
        location: '/processor/closing',
        icon: Icons.play_circle_outline,
        keywords: 'звіт оборотно-сальдова перевірка',
      );
      final found = searchPaletteMatches([closing, ...all], 'звіт оборотно');
      expect([for (final (c, _) in found) c], [trial, closing]);
      final (_, words) = found.first;
      expect(words.rank, SearchRank.words);
      expect(
        [for (final (a, b) in words.ranges) trial.label.substring(a, b)],
        ['Звіт', 'Оборотно'],
      );
      // The kind alone: the reports before what has «звіт» in its keywords.
      final byKind = searchPalette([closing, ...all], 'звіт');
      expect(byKind.indexOf(trial), lessThan(byKind.indexOf(closing)));
      expect(byKind.first, reports, reason: 'the name «Звіти» still first');
    });

    test('the prefix of the numbers is as good as the name: «пко» takes '
        'the order before the initials «П…к…о…»', () {
      expect(searchPalette(all, 'пко'), [receipt, course]);
    });

    test('an exact name stays first, a loose match never pushes it down', () {
      expect(searchPalette(all, 'звіти').first, reports);
      expect(searchPalette(all, 'звіт').first, reports);
    });
  });

  testWidgets('Ctrl+K highlights what the query found in each command', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    await palette.search('осв');
    expect(
      palette.entries.first,
      contains('Звіт: Оборотно-сальдова відомість'),
    );
    expect(palette.marked.first, ['О', 'с', 'в']);
    await palette.search('картка рах');
    expect(palette.entries.first, contains('Звіт: Картка рахунку'));
    expect(palette.marked.first, ['Картка рах']);
    await palette.runSelected();
    expect(app.location, '/reports/account_card');
  });

  // The reference set of an accountant's phrases (`palette_phrases.json`): on a
  // metadata fixture with the real names, each phrase gives its command first
  // (or among the first three), along with what the server search finds for it.
  // The golden test `palette_phrases` keeps this pinned data equal to the
  // `api.search` of the real build.
  group('the phrases of an accountant', () {
    final table = asJsonMap(
      jsonDecode(
        File('test/shell/app_shell/command_palette/palette_phrases.json')
            .readAsStringSync(),
      ),
    );
    final commands = [
      for (final c in table['commands'] as List)
        () {
          final r = JsonReader(asJsonMap(c));
          return PaletteCommand(
            label: r.requireString('label'),
            category: r.requireString('category'),
            location: '/${r.requireString('label')}',
            icon: Icons.circle_outlined,
            keywords: r.stringOr('keywords', ''),
            aliases: r.stringList('aliases'),
            ref: r.optString('ref'),
          );
        }(),
    ];
    final phrases = [for (final p in table['phrases'] as List) asJsonMap(p)];
    // The synonyms of the help (`engine/docs/help/synonyms.yaml`), as the
    // palette has them (`paletteSynonymsProvider`).
    final synonyms = <String, String>{
      for (final line in File('../docs/help/synonyms.yaml').readAsLinesSync())
        if (!line.startsWith('#') && line.contains(': '))
          searchFold(line.substring(0, line.indexOf(': ')).trim()): searchFold(
            line.substring(line.indexOf(': ') + 2).trim(),
          ),
    };
    test('the table has the phrases of the findings', () {
      expect(phrases.length, greaterThanOrEqualTo(30));
      for (final q in ['Податковий статус', 'премія', 'резерв відпусток']) {
        expect(phrases.map((p) => p['query']), contains(q));
      }
    });
    for (final p in phrases) {
      final r = JsonReader(p);
      final query = r.requireString('query');
      test('«$query»', () {
        final hits = [
          for (final h in (p['server'] as List?) ?? const [])
            PaletteHit.fromJson(asJsonMap(h)),
        ];
        final found = [
          for (final c in searchPalette(commands, query, synonyms, hits))
            c.label,
        ];
        if (r.optString('first') case final first?) {
          expect(found, isNotEmpty);
          expect(found.first, first, reason: 'знайдено: ${found.take(5)}');
        }
        if (r.optString('top3') case final top?) {
          expect(found.take(3), contains(top), reason: '$found');
        }
      });
    }
  });

  // An option of the policy the server finds is a command that opens the
  // settings on it
  testWidgets('Ctrl+K «резерв відпусток» opens the option of the policy', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('api.search', {
        'items': [
          {
            'kind': 'SETTING',
            'ref': 'policy:payroll.vacationReserve',
            'label': 'Забезпечення виплат відпусток (471)',
            'module': 'payroll',
            'whole': true,
            'target': {
              'kind': 'SETTINGS',
              'tab': 'ACCOUNTING',
              'option': 'payroll.vacationReserve',
            },
          },
        ],
      });
    final app = await pumpApp(tester, rpc);
    final palette = await app.shell.openPalette();
    await palette.search('резерв відпусток');
    expect(
      palette,
      showsText('Налаштування: Забезпечення виплат відпусток (471)'),
    );
    expect(
      palette.entries.first,
      contains('Налаштування: Забезпечення виплат відпусток (471)'),
    );
    final asked = rpc.calls.lastWhere((c) => c.method == 'api.search');
    expect(asked.params['kinds'], [for (final k in paletteServerKinds) k.wire]);
    await palette.runSelected();
    // The target link opens the policy with the cursor on the option.
    expect(
      app.location,
      '/settings?tab=accounting&option=payroll.vacationReserve',
    );
  });

  // A server without `api.search` (an older one): the palette keeps its own
  // commands and reports nothing.
  testWidgets('Ctrl+K works without the search of the server', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    final palette = await app.shell.openPalette();
    await palette.search('картка');
    expect(app.screen, showsText('Звіт: Картка рахунку'));
  });
}
