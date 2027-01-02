import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/period_range.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_journal_page/document_journal_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

final _rows = [
  {
    'id': invoiceId,
    'type': 'trade.sales_invoice',
    'typeLabel': 'Реалізація товарів і послуг',
    'number': 'РН-000012',
    'date': '2026-03-15',
    'status': 'POSTED',
    'deletionMark': false,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': 'Перша поставка',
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
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': '',
  },
];

FakeRpc _rpc() => standardRpc()
  ..on('doc.list', (p) => {'items': _rows, 'total': 2})
  ..onValue('doc.get', invoiceJson(status: 'POSTED'));

void main() {
  testWidgets('journal loads the working period of the active organization', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    expect(rpc.lastParams('doc.list'), {
      'org': orgId,
      'from': '2026-03-01',
      'to': '2026-03-31',
      'limit': 100,
      'offset': 0,
    });
    expect(app.screen.first(DocumentJournalHarness.kind), isShown);
    final table = app.journal.table;
    expect(table.cell(0, 'Внутрішній №').text, 'РН-000012');
    expect(app.screen, showsText('РН-000012'));
    expect(table.cell(0, 'Дата').text, '15.03.2026');
    expect(app.screen, showsText('15.03.2026'));
    expect(table.columnTexts('Сума'), ['1 440,00', '1 440,00']);
    expect(app.screen, showsText('1 440,00', times: 2));
    final deleted = table.cell(1, 'Внутрішній №');
    expect(deleted.text, 'НБ-000004');
    expect(deleted.textStyle?.decoration, TextDecoration.lineThrough);
  });

  testWidgets('the column of the state marks the exception only: a draft, not '
      'a posted document nor one that is never posted', (tester) async {
    final rpc = _rpc()
      ..onValue('meta.documentTypes', [
        for (final t in documentTypes)
          t['code'] == 'cash.bank_receipt' ? {...t, 'postable': false} : t,
      ])
      ..on(
        'doc.list',
        (p) => {
          'items': [
            _rows.first,
            {..._rows.last, 'deletionMark': false},
            {
              ..._rows.first,
              'id': '0192f000-0000-7000-8000-0000000000d3',
              'number': 'РН-000013',
              'status': 'DRAFT',
            },
          ],
          'total': 3,
        },
      );
    final app = await pumpApp(tester, rpc, location: '/documents');
    final table = app.journal.table;
    expect(table.cell(0, 'Стан').text, '');
    expect(table.cell(1, 'Стан').text, '');
    expect(table.cell(2, 'Стан').text, 'Чернетка');
  });

  testWidgets('the filters of a wide window stand in one line over the whole '
      'width of the table', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents',
      // The letters of the test font are twice as wide as the real ones, with
      // which 1440 px are enough.
      window: const Size(1920, 1080),
    );
    final journal = app.journal;
    final filters = [
      journal.typeFilter.rect,
      journal.period.rect,
      journal.dateMode.rect,
      journal.statusFilter.rect,
      journal.searchField.rect,
    ];
    for (final (i, r) in filters.indexed.skip(1)) {
      expect(r.left, greaterThan(filters[i - 1].right), reason: '$i');
      // The boxes stand on one line; a field has its name over the box.
      expect(r.bottom, closeTo(filters.first.bottom, 1), reason: '$i');
    }
    expect(filters.first.left, closeTo(journal.table.rect.left, 1));
    expect(filters.last.right, closeTo(journal.table.rect.right, 1));
  });

  testWidgets('the journal of one kind does not repeat it in every row; the '
      'journal of all documents names it', (tester) async {
    final one = await pumpApp(
      tester,
      _rpc(),
      location: '/documents?type=trade.sales_invoice',
    );
    expect(one.journal.table.shownColumns, isNot(contains('Вид документа')));
    expect(one.journal.table.shownColumns, contains('Внутрішній №'));
    final all = await pumpApp(tester, _rpc(), location: '/documents');
    expect(all.journal.table.shownColumns, contains('Вид документа'));
  });

  testWidgets('every row has the picture of its document before the words, and '
      'so has its card on a phone', (tester) async {
    for (final window in [const Size(1920, 1080), WindowSize.phone]) {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents',
        window: window,
      );
      final table = app.journal.table;
      expect(
        [
          for (final (i, _) in _rows.indexed)
            table.row(i).first(GlassIconHarness.kind).picture,
        ],
        [GlassIcons.docSale, GlassIcons.docBankIn],
        reason: '$window',
      );
    }
  });

  // A limitation stated in the «Платформа» help: the journal has no postings
  // panel for the selected document; the postings are in its form.
  testWidgets('a selected posted document shows no postings panel under the '
      'journal', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    final journal = app.journal;
    await journal.table.rowWithText('РН-000012').select();
    expect(journal.selectedId, invoiceId);
    expect(journal.postingsPanel.tabs, isNotShown);
    expect(journal.postingsPanel.glTable, isNotShown);
  });

  testWidgets('a foreign currency sum shows its currency', (tester) async {
    final rpc = standardRpc()
      ..on(
        'doc.list',
        (p) => {
          'items': [
            {..._rows[0], 'total': '30000.00', 'currency': 'USD'},
            {..._rows[1], 'total': '72000.00'},
          ],
          'total': 2,
        },
      );
    final app = await pumpApp(tester, rpc, location: '/documents');
    final table = app.journal.table;
    expect(table.columnTexts('Сума'), ['30 000,00 USD', '72 000,00']);
  });

  testWidgets('a payroll document without a counterparty shows whom it '
      'concerns (it-diia2-12)', (tester) async {
    final rpc = standardRpc()
      ..on(
        'doc.list',
        (p) => {
          'items': [
            {
              ..._rows[0],
              'counterparty': null,
              r'counterparty$': null,
              r'party$': 'Гончар Павло Ігорович',
            },
            {..._rows[1], r'counterparty$': null},
          ],
          'total': 2,
        },
      );
    final app = await pumpApp(tester, rpc, location: '/documents');
    // The column is named by its rows (the rule of «Нещодавні»:
    // DocListItem.partyColumnLabel).
    expect(app.journal.table.columnTexts('Працівник'), [
      'Гончар Павло Ігорович',
      '',
    ]);
  });

  testWidgets('a page with counterparties and employees names the column '
      '«Контрагент або працівник»; nobody named — «Контрагент»', (
    tester,
  ) async {
    var items = [
      _rows[0],
      {
        ..._rows[1],
        'counterparty': null,
        r'counterparty$': null,
        r'party$': 'Гончар Павло Ігорович',
      },
    ];
    final rpc = standardRpc()
      ..on('doc.list', (p) => {'items': items, 'total': items.length});
    final app = await pumpApp(tester, rpc, location: '/documents');
    expect(app.journal.table.columnTexts('Контрагент або працівник'), [
      'ТОВ «Альфа»',
      'Гончар Павло Ігорович',
    ]);

    items = [
      {..._rows[0], 'counterparty': null, r'counterparty$': null},
    ];
    // A new query of the journal (the search) brings a page without parties.
    await app.journal.search('Перша');
    expect(app.journal.table.columns, contains('Контрагент'));
  });

  testWidgets('filters go to doc.list parameters', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents?type=trade.sales_invoice',
    );
    final journal = app.journal;
    expect(rpc.lastParams('doc.list')['types'], ['trade.sales_invoice']);
    expect(journal.title, 'Реалізації товарів і послуг');
    expect(app.screen, showsText('Реалізації товарів і послуг', times: null));

    await journal.filterStatus('Проведені');
    expect(rpc.lastParams('doc.list')['status'], 'POSTED');

    await journal.search('Альфа');
    expect(rpc.lastParams('doc.list')['search'], 'Альфа');

    // Changing the working period moves the date range («Робочий період»).
    final nextMonth = app.screen.buttonWithTooltip('Наступний місяць');
    await nextMonth.tap();
    expect(rpc.lastParams('doc.list')['from'], '2026-04-01');
    expect(rpc.lastParams('doc.list')['to'], '2026-04-30');

    // A date typed by hand switches to «Довільний», so the top bar no longer
    // moves it.
    await journal.from.commitText('10.03.2026');
    expect(rpc.lastParams('doc.list')['from'], '2026-03-10');
    expect(rpc.lastParams('doc.list')['to'], '2026-04-30');
    await nextMonth.tap();
    expect(rpc.lastParams('doc.list')['from'], '2026-03-10');
    expect(rpc.lastParams('doc.list')['to'], '2026-04-30');

    // Back to «Робочий період»: the dates of the top bar (May).
    await journal.chooseDateMode(JournalDateMode.period);
    expect(rpc.lastParams('doc.list')['from'], '2026-05-01');
    expect(rpc.lastParams('doc.list')['to'], '2026-05-31');
  });

  testWidgets(
    '«Період» in one frame: a short form sets both ends and the journal reads its rows once',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents');
      final journal = app.journal;
      expect(journal.period.label, 'Період');
      final before = rpc.count('doc.list');
      await journal.from.commitText('1кв2026');
      expect(rpc.count('doc.list'), before + 1);
      expect(rpc.lastParams('doc.list')['from'], '2026-01-01');
      expect(rpc.lastParams('doc.list')['to'], '2026-03-31');
      expect(journal.dateModeValue, JournalDateMode.custom);
      expect(journal.period.text, '01.01.2026 — 31.03.2026');
    },
  );

  testWidgets('a ready period of «Період» sets both ends with one read; the '
      'keys of the journal act after it (Ins)', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    final before = rpc.count('doc.list');
    // The business date is 20.03.2026: «Минулий місяць» is February.
    await journal.period.choosePreset(PeriodPreset.lastMonth);
    expect(rpc.count('doc.list'), before + 1);
    expect(rpc.lastParams('doc.list')['from'], '2026-02-01');
    expect(rpc.lastParams('doc.list')['to'], '2026-02-28');
    expect(journal.dateModeValue, JournalDateMode.custom);
    await journal.keys.insertRow();
    expect(journal.createTypeDialog.title, 'Вид документа');
  });

  testWidgets('«Довільний» filter is kept per type and survives a reopen', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    await journal.chooseDateMode(JournalDateMode.custom);
    await journal.from.commitText('01.01.2025');
    expect(jsonDecode(app.store.getString('ui.pref.journal.filter.all')!), {
      'mode': 'custom',
      'from': '2025-01-01',
      'to': '2026-03-31',
    });
    expect(rpc.paramsOf('ui.prefs.set').last, {
      'values': {
        'journal.filter.all': {
          'mode': 'custom',
          'from': '2025-01-01',
          'to': '2026-03-31',
        },
      },
    });
  });

  testWidgets('a saved «Довільний» filter is the first load', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents?type=trade.sales_invoice',
      store: {
        'session.period': '2025-12',
        'ui.pref.journal.filter.trade.sales_invoice':
            '{"mode":"custom","from":"2025-01-01","to":"2025-12-31"}',
      },
    );
    expect(rpc.paramsOf('doc.list').first['from'], '2025-01-01');
    expect(rpc.paramsOf('doc.list').first['to'], '2025-12-31');
    expect(app.journal.dateModeValue, JournalDateMode.custom);
    expect(app.journal.dateMode.selectedLabel, JournalDateMode.custom.label);
  });

  testWidgets('the filter and sort of the base replace the browser cache', (
    tester,
  ) async {
    // Another computer saved «Довільний» 2025 and a sort by amount, while this
    // browser still has October 2026 in its cache. The page starts with the
    // cache and follows the database once `ui.prefs.get` responds.
    final rpc = _rpc()
      ..onValue('ui.prefs.get', {
        'values': {
          'journal.filter.trade.sales_invoice': {
            'mode': 'custom',
            'from': '2025-01-01',
            'to': '2025-12-31',
          },
          'sort.journal.trade.sales_invoice': {'key': 'total', 'asc': false},
        },
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents?type=trade.sales_invoice',
      store: {
        'session.period': '2026-10',
        'ui.pref.journal.filter.trade.sales_invoice':
            '{"mode":"custom","from":"2026-10-01","to":"2026-10-31"}',
      },
    );
    final last = rpc.lastParams('doc.list');
    expect(last['from'], '2025-01-01');
    expect(last['to'], '2025-12-31');
    expect(last['orderBy'], 'TOTAL');
    expect(last['ascending'], false);
    expect(app.journal.from.text, '01.01.2025');
    expect(app.screen, showsText('01.01.2025'));
    // Nothing is written back, because the values came from the database.
    expect(
      rpc
          .paramsOf('ui.prefs.set')
          .where(
            (p) => (p['values'] as Map).containsKey(
              'journal.filter.trade.sales_invoice',
            ),
          ),
      isEmpty,
    );
    expect(
      jsonDecode(
        app.store.getString('ui.pref.journal.filter.trade.sales_invoice')!,
      ),
      {'mode': 'custom', 'from': '2025-01-01', 'to': '2025-12-31'},
    );
  });

  testWidgets('a route filter is not replaced by the filter of the base', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('ui.prefs.get', {
        'values': {
          'journal.filter.all': {
            'mode': 'custom',
            'from': '2025-01-01',
            'to': '2025-12-31',
          },
        },
      });
    await pumpApp(
      tester,
      rpc,
      location: '/documents?status=draft&from=2025-12-01&to=2026-10-30',
    );
    expect(rpc.lastParams('doc.list')['from'], '2025-12-01');
    expect(rpc.lastParams('doc.list')['to'], '2026-10-30');
  });

  testWidgets('a route filter (dashboard) gives status and dates', (
    tester,
  ) async {
    final rpc = _rpc();
    await pumpApp(
      tester,
      rpc,
      location: '/documents?status=draft&from=2025-12-01&to=2026-10-30',
    );
    expect(rpc.lastParams('doc.list'), {
      'org': orgId,
      'from': '2025-12-01',
      'to': '2026-10-30',
      'status': 'DRAFT',
      'limit': 100,
      'offset': 0,
    });
  });

  testWidgets('sorting is done by the server and «Завантажити ще» keeps it', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..on('doc.list', (p) => {'items': _rows, 'total': 150});
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    expect(rpc.lastParams('doc.list').containsKey('orderBy'), isFalse);

    await journal.table.sortBy('Сума');
    expect(rpc.lastParams('doc.list')['orderBy'], 'TOTAL');
    expect(rpc.lastParams('doc.list')['ascending'], true);
    expect(rpc.lastParams('doc.list')['offset'], 0);

    await journal.table.sortBy('Сума');
    expect(rpc.lastParams('doc.list')['orderBy'], 'TOTAL');
    expect(rpc.lastParams('doc.list')['ascending'], false);

    expect(app.screen, showsTextContaining('Завантажити ще'));
    await journal.loadMoreButton.tap();
    expect(rpc.lastParams('doc.list')['orderBy'], 'TOTAL');
    expect(rpc.lastParams('doc.list')['ascending'], false);
    expect(rpc.lastParams('doc.list')['offset'], 2);
    expect(jsonDecode(app.store.getString('ui.pref.sort.journal.all')!), {
      'key': 'total',
      'asc': false,
    });

    // Third click: the default order (no orderBy).
    await journal.table.sortBy('Сума');
    expect(rpc.lastParams('doc.list').containsKey('orderBy'), isFalse);
    expect(rpc.lastParams('doc.list').containsKey('ascending'), isFalse);

    // The icon column of the status is named «Стан» in its sort tooltip
    // (it has no header text).
    const status = 'Сортувати за «Стан» (клацання — ↑/↓)';
    expect(app.screen, showsTooltip(status));
    await journal.sortHeaderWithTooltip(status).tap();
    expect(rpc.lastParams('doc.list')['orderBy'], 'STATUS');

    // Every column of the journal has a server key.
    for (final (label, key) in [
      ('Дата', 'date'),
      ('Внутрішній №', 'number'),
      ('Вид документа', 'type'),
      ('Контрагент', 'counterparty'),
      ('Коментар', 'comment'),
    ]) {
      await journal.table.sortBy(label);
      expect(
        rpc.lastParams('doc.list')['orderBy'],
        key.toUpperCase(),
        reason: label,
      );
    }
  });

  testWidgets('a stored sort is the first load', (tester) async {
    final rpc = _rpc();
    await pumpApp(
      tester,
      rpc,
      location: '/documents',
      store: {
        'session.period': '2026-03',
        'ui.pref.sort.journal.all': '{"key":"number","asc":false}',
      },
    );
    expect(rpc.paramsOf('doc.list').first['orderBy'], 'NUMBER');
    expect(rpc.paramsOf('doc.list').first['ascending'], false);
  });

  testWidgets(
    'Enter opens the selected document, Ctrl+Enter posts, Del marks',
    (tester) async {
      final rpc = _rpc()
        ..onValue('doc.post', invoiceJson(status: 'POSTED'))
        ..onValue('doc.markDeleted', invoiceJson())
        ..onValue('doc.movements.get', movementsJson);
      final app = await pumpApp(tester, rpc, location: '/documents');
      final keys = app.journal.keys;

      await keys.submit();
      expect(rpc.lastParams('doc.post'), {'id': invoiceId});
      expect(app.screen, showsText('Документ проведено'));

      await keys.send(LogicalKeyboardKey.arrowDown);
      await keys.deleteRow();
      // The second row is already marked, so the mark is removed.
      expect(rpc.lastParams('doc.markDeleted'), {
        'id': paymentId,
        'mark': false,
      });

      await keys.send(LogicalKeyboardKey.arrowUp);
      await keys.enter();
      expect(app.location, '/documents/$invoiceId');
      expect(app.screen, showsTextContaining('РН-000012 від 15.03.2026'));
    },
  );

  // The journal table must not let ⌘↵ through as Enter, which would open the
  // document instead of posting it.
  testWidgets('on a Mac ⌘↵ posts the selected document and does not open it', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('doc.post', invoiceJson(status: 'POSTED'));
    final app = await pumpApp(tester, rpc, location: '/documents');
    await app.journal.keys.submit();
    expect(rpc.lastParams('doc.post'), {'id': invoiceId});
    expect(app.location, '/documents');
    expect(app.journal.postButton.label, 'Провести');
    expect(app.journal.postButton.tooltip, contains('(⌘↵)'));
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('Ins without a type filter asks for the document type', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(tester, rpc, location: '/documents');
    await app.journal.keys.insertRow();
    final ask = app.journal.createTypeDialog;
    expect(ask.title, 'Вид документа');
    expect(app.screen, showsText('Вид документа', times: null));
    expect(
      ask.entry('trade.sales_invoice').label,
      'Реалізація товарів і послуг',
    );
    await ask.choose('trade.sales_invoice');
    expect(app.location, '/documents/new/trade.sales_invoice');
    expect(rpc.lastParams('doc.new'), {
      'type': 'trade.sales_invoice',
      'org': orgId,
      'date': '2026-03-20',
    });
  });

  testWidgets('F9 copies the selected document into a new form', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('doc.copy', invoiceJson(id: null))
      ..onValue('period.lock.get', {'org': orgId, 'lockDate': null});
    final app = await pumpApp(tester, rpc, location: '/documents');
    await app.journal.keys.send(LogicalKeyboardKey.f9);
    expect(rpc.lastParams('doc.copy')['id'], invoiceId);
    expect(app.location, '/documents/new/trade.sales_invoice');
    expect(rpc.count('doc.new'), 0);
  });

  testWidgets('the commands of a row follow its availableActions', (
    tester,
  ) async {
    const reason = 'Період до 31.03.2026 закрито';
    final rpc = standardRpc()
      ..on(
        'doc.list',
        (p) => {
          'items': [
            {
              ..._rows[0],
              'availableActions': [
                {'id': 'copy', 'enabled': true},
                {'id': 'markDeletion', 'enabled': false, 'reason': reason},
                {'id': 'post', 'enabled': false, 'reason': reason},
                {'id': 'unpost', 'enabled': false, 'reason': reason},
                {'id': 'print', 'enabled': true},
              ],
            },
            _rows[1],
          ],
          'total': 2,
        },
      );
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    expect(journal.postButton.isEnabled, isFalse);
    expect(app.screen, showsTooltip(reason));
    final menu = await journal.moreActions.open();
    expect(menu.canRun('unpost'), isFalse);
    expect(menu.reasonOf('unpost'), reason);
    await journal.keys.escape();
    await journal.keys.submit();
    await journal.keys.deleteRow();
    expect(rpc.count('doc.post'), 0);
    expect(rpc.count('doc.markDeleted'), 0);
    expect(journal.deletionMarkDialog, isNotShown);

    // The next row has no action list, so everything can be tried.
    await journal.keys.send(LogicalKeyboardKey.arrowDown);
    await journal.settle();
    expect(journal.postButton.isEnabled, isTrue);
    expect(journal.postButton.label, 'Провести');
    expect(journal.postButton.tooltip, contains('(Ctrl+Enter)'));
  });

  testWidgets('server push refreshes the journal', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    final before = rpc.count('doc.list');
    app.feed.push({'entity': 'DOCUMENT', 'id': invoiceId, 'action': 'POSTED'});
    await app.screen.settle();
    expect(rpc.count('doc.list'), before + 1);
  });

  // A mouse press on a header must leave the keyboard in the list. The search
  // that holds the keyboard gives it up on the same press (`onTapOutside`),
  // after the list has asked for it, which would leave the keyboard with
  // nobody, so that Ins, Ctrl+A and Ctrl+C do nothing.
  testWidgets('a click on a header from the search: the keyboard is in the '
      'list, Ins acts', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    final journal = app.journal;
    await journal.searchField.focus();
    expect(journal.searchField.hasFocus, isTrue);
    await journal.table.headerLabel('Дата').labelText.click();
    expect(journal.table.hasFocus, isTrue);
    await journal.keys.insertRow();
    expect(journal.createTypeDialog.title, 'Вид документа');
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));
}
