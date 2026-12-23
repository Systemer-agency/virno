// Checks «Журнал змін»: filters → audit.operation.list, the cursor, the details
// of an operation, «до/після», «Відкрити» / «Показати зміни», a PDF with the
// same filters and «Перевірити цілісність».
import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period_range.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/history/audit_journal_page/audit_verify_dialog/audit_verify_dialog.dart';
import 'package:oblik/features/print/print_actions.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/fixtures_history.dart';
import '../../../support/test_app.dart';
import 'audit_journal_page_harness.dart';

class _RecordingOpener implements PdfOpener {
  final targets = <PrintTarget>[];

  @override
  Future<String> open(PrintTarget target) async {
    targets.add(target);
    return 'Відкрито';
  }
}

AuditJournalPageHarness _page(TestApp app) =>
    app.harness(AuditJournalPageHarness.kind);

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.list', page([]))
  ..on('audit.operation.list', (p) {
    final cursor = p['cursor'] as int?;
    return cursor == null
        ? auditPageJson(next: 811)
        : auditPageJson(firstId: 700);
  })
  ..on('audit.operation.get', (p) {
    final id = p['id'] as int;
    final op = asJsonList(auditPageJson()['items'])
        .map((o) => asJsonMap(o))
        .firstWhere((o) => o['id'] == id, orElse: () => {'id': id});
    return {
      ...op,
      'params': {
        'doc': {'id': invoiceId, 'number': 'РН-000012'},
      },
    };
  })
  ..onValue('audit.stats.get', {
    'ops': 12345,
    'entries': 20000,
    'oldestAt': '2025-01-03T08:00:00Z',
    'retentionDays': 1095,
  })
  ..onValue('user.list', [
    userJson(annaId, 'Анна Коваль'),
    userJson(olegId, 'Олег Петренко'),
  ])
  ..onValue('doc.version.diff', docDiffJson());

void main() {
  setUpAll(loadAppFonts);
  testWidgets('the working period, filters, the cursor and the '
      'details of an operation', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    final page = _page(app);
    expect(rpc.lastParams('audit.operation.list'), {
      'from': '2026-03-01',
      'to': '2026-03-31',
      'limit': 100,
    });
    expect(
      app.screen,
      showsTextContaining('Проведено «Реалізація', times: null),
    );
    expect(app.screen, showsText('192.168.1.15'));
    expect(app.screen, showsText('цей комп\'ютер', times: null));
    expect(
      app.screen,
      showsTextContaining(
        'мінімум — 1095 днів). Операцій: 12345, '
        'найдавніша — 03.01.2025',
      ),
    );
    // The first operation is selected: its details with «Відкрити».
    expect(rpc.lastParams('audit.operation.get'), {'id': 812});
    expect(page.openButton(3001), isShown);
    expect(page.diffButton(3001), isShown);
    // The table part by its label and the changes in words, not «goods: ~1».
    expect(app.screen, showsTextContaining('Товари: змінено 1 рядок'));

    // Filters: Олег, «Документи».
    await page.user(olegId).toggle();
    await page.changeKind('DOCUMENT').toggle();
    expect(rpc.lastParams('audit.operation.list'), {
      'from': '2026-03-01',
      'to': '2026-03-31',
      'users': [olegId],
      'kinds': ['DOCUMENT'],
      'entity': 'DOCUMENT',
      'limit': 100,
    });

    // Search waits for the typing to stop.
    await page.searchField.search(
      'РН-000012',
      debounce: const Duration(milliseconds: 450),
    );
    expect(rpc.lastParams('audit.operation.list')['search'], 'РН-000012');

    // More by the cursor.
    await page.moreButton.tap();
    expect(rpc.lastParams('audit.operation.list')['cursor'], 811);

    // «Показати зміни»: version 2 → 3 of the document.
    await page.diffButton(3001).tap();
    expect(rpc.lastParams('doc.version.diff'), {
      'id': invoiceId,
      'from': 2,
      'to': 3,
    });
  });

  testWidgets('an operation through an AI agent: the name of the person '
      'who issued the token, marked «через ШІ-агента»', (tester) async {
    final rpc = _rpc()
      ..on('audit.operation.list', (_) {
        final journal = auditPageJson();
        final first = asJsonMap(asJsonList(journal['items']).first);
        return {
          ...journal,
          'items': [
            {
              ...first,
              'user': {'id': annaId, 'name': 'Анна Коваль', 'kind': 'AGENT'},
            },
          ],
        };
      });
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    expect(app.screen, showsText('Анна Коваль · через ШІ-агента', times: null));
    expect(app.screen, isNot(showsTextContaining('Агент:')));
  });

  testWidgets('settings show «до/після»', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    final page = _page(app);
    await page.selectOperation('Змінено облікову політику');
    expect(rpc.lastParams('audit.operation.get'), {'id': 811});
    expect(page.beforeAfter, isShown);
    expect(app.screen, showsText('fifo'));
    expect(app.screen, showsText('average'));
  });

  testWidgets('an object of a kind a module declares is named by the registry '
      'of the server', (tester) async {
    // The module «Фінансова звітність» declares `statements` in its manifest.
    // The record has neither its own label nor its own type.
    final op = {
      'id': 900,
      'at': '2026-03-15T10:00:00Z',
      'user': {'id': annaId, 'name': 'Анна Коваль'},
      'kind': 'reporting',
      'kindLabel': 'Звітність',
      'method': 'statements.approval.setStatus',
      'title': 'Затверджено фінансову звітність',
      'client': 'local',
      'objects': 1,
      'entries': [
        {
          'id': 4000,
          'action': 'CHANGED',
          'actionLabel': 'Змінено',
          'entity': 'STATEMENTS',
          'entityLabel': 'Фінансова звітність',
          'entityId': orgId,
        },
      ],
      'moreEntries': 0,
    };
    final rpc = _rpc()
      ..onValue('audit.operation.list', {
        'items': [op],
      })
      ..onValue('audit.operation.get', op);
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    final page = _page(app);
    await page.selectOperation('Затверджено фінансову звітність');
    expect(page.details, showsText('Змінено · Фінансова звітність'));
  });

  testWidgets('«Об\'єкт» counts the objects of the server, not the records: '
      'two records of one user are one object, so are the card of an '
      'organization and its policy', (tester) async {
    // User.create writes «створено» and «ролі» of the same user, which count as
    // one object; a payment of two documents counts as two.
    Map<String, Object?> entry(int id, String action, String label) => {
      'id': id,
      'action': action,
      'actionLabel': action,
      'entity': 'USER',
      'entityLabel': 'Користувач',
      'entityId': 'u-$label',
      'label': label,
    };
    final rpc = _rpc()
      ..onValue('audit.operation.list', {
        'items': [
          {
            'id': 901,
            'at': '2026-03-15T10:00:00Z',
            'kind': 'users',
            'method': 'user.create',
            'title': 'Створено користувача «Ірина Тестова»',
            'objects': 1,
            'entries': [
              entry(4001, 'USER_CREATE', 'Ірина Тестова'),
              entry(4002, 'ROLES_SET', 'Ірина Тестова'),
            ],
          },
          {
            'id': 902,
            'at': '2026-03-15T09:00:00Z',
            'kind': 'users',
            'method': 'access.userRoles.set',
            'title': 'Ролі користувачів',
            'objects': 2,
            'entries': [entry(4003, 'ROLES_SET', 'Олег Петренко')],
            'moreEntries': 1,
          },
          {
            // An organization's card and its policy are two records of one
            // object under two kinds. With the cash desk and the tax status
            // document, the four records make three objects.
            'id': 903,
            'at': '2026-03-15T08:00:00Z',
            'kind': 'settings',
            'method': 'org.create',
            'title': 'Організація з політикою (об\'єктів: 3)',
            'objects': 3,
            'entries': [
              {
                'id': 4004,
                'action': 'CREATE',
                'actionLabel': 'Створено',
                'entity': 'CATALOG',
                'entityLabel': 'Елемент довідника',
                'entityId': 'org-n',
                'label': 'Організація: ТОВ «Нова Тест»',
              },
              {
                'id': 4005,
                'action': 'SET_POLICY',
                'actionLabel': 'Змінено облікову політику',
                'entity': 'ORGANIZATION',
                'entityLabel': 'Організація',
                'entityId': 'org-n',
                'label': 'ТОВ «Нова Тест»',
              },
            ],
            'moreEntries': 2,
          },
        ],
      });
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    expect(app.screen, showsText('Ірина Тестова'));
    expect(app.screen, showsText('Олег Петренко і ще 1'));
    expect(app.screen, isNot(showsTextContaining('Ірина Тестова і ще')));
    expect(app.screen, showsText('Організація: ТОВ «Нова Тест» і ще 2'));
  });

  testWidgets('«Відкрити» opens the document of an entry', (tester) async {
    final rpc = _rpc()..onValue('doc.get', invoiceJson());
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    await _page(app).openButton(3001).tap();
    expect(app.location, AppRoutes.document(invoiceId));
  });

  testWidgets('«Довільний»: «Період» in one frame — a short form or a ready '
      'period sets both ends and the journal reads once', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    final page = _page(app);
    await page.periodMode.choose('Довільний');
    expect(page.period.text, '01.03.2026 — 31.03.2026');
    var before = rpc.count('audit.operation.list');
    await page.period.start.commitText('1кв2026');
    expect(rpc.count('audit.operation.list'), before + 1);
    expect(rpc.lastParams('audit.operation.list'), {
      'from': '2026-01-01',
      'to': '2026-03-31',
      'limit': 100,
    });
    before = rpc.count('audit.operation.list');
    await page.period.choosePreset(PeriodPreset.lastMonth);
    expect(rpc.count('audit.operation.list'), before + 1);
    expect(rpc.lastParams('audit.operation.list'), {
      'from': '2026-02-01',
      'to': '2026-02-28',
      'limit': 100,
    });
    // «Увесь час» sends no dates again.
    await page.periodMode.choose('Увесь час');
    expect(rpc.lastParams('audit.operation.list'), {'limit': 100});
  });

  testWidgets('an empty working period offers «Показати за весь час»', (
    tester,
  ) async {
    final rpc = _rpc()
      ..on(
        'audit.operation.list',
        (p) => p['from'] == null ? auditPageJson() : {'items': <Object?>[]},
      );
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    final page = _page(app);
    expect(page.empty, isShown);
    await page.showAllButton.tap();
    expect(rpc.lastParams('audit.operation.list'), {'limit': 100});
    expect(page.empty, isNotShown);
    expect(
      app.screen,
      showsTextContaining('Проведено «Реалізація', times: null),
    );
  });

  testWidgets('without the report audit_journal there is no PDF / CSV', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: AppRoutes.adminAudit);
    final page = _page(app);
    expect(page.pdfButton, isNotShown);
    expect(page.csvButton, isNotShown);
  });

  testWidgets('an object filter from the history shows all its changes', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.auditJournal(entity: 'DOCUMENT', entityId: invoiceId),
    );
    expect(rpc.lastParams('audit.operation.list'), {
      'entity': 'DOCUMENT',
      'entityId': invoiceId,
      'limit': 100,
    });
    expect(_page(app).objectClearButton, isShown);
  });

  testWidgets('PDF is the report audit_journal with the same filters', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('meta.reports', [
        ...reportsMeta,
        {
          'code': 'audit_journal',
          'label': 'Журнал змін',
          'params': <Object?>[],
        },
      ]);
    final opener = _RecordingOpener();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.auditJournal(user: olegId),
      overrides: [pdfOpenerProvider.overrideWithValue(opener)],
    );
    await _page(app).pdfButton.tap();
    final target = opener.targets.single as ReportPrint;
    expect(target.code, 'audit_journal');
    expect(target.params, {
      'from': '2026-03-01',
      'to': '2026-03-31',
      'users': [olegId],
    });
  });

  testWidgets('«Перевірити цілісність» checks in portions', (tester) async {
    final rpc = _rpc()
      ..on(
        'audit.chain.check',
        (p) => p['fromId'] == null
            ? {'ok': true, 'checked': 50000, 'nextFromId': 50001}
            : {'ok': true, 'checked': 120, 'headId': 50120},
      );
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    final dialog = await _page(app).verify();
    expect(rpc.paramsOf('audit.chain.check'), [
      <String, Object?>{},
      {'fromId': 50001},
    ]);
    expect(dialog.ok.value, 'Журнал цілісний: перевірено 50120 операцій.');
    expect(operationsText(4), '4 операції');
    expect(operationsText(21), '21 операцію');
    expect(
      app.screen,
      showsText('Журнал цілісний: перевірено 50120 операцій.'),
    );
  });

  testWidgets('a broken chain names the operation and the reason', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('audit.chain.check', {
        'ok': false,
        'checked': 4,
        'broken': {'id': 5, 'at': '2026-03-15T09:20:00Z', 'reason': 'entries'},
      });
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminAudit);
    final dialog = await _page(app).verify();
    expect(dialog.broken, isShown);
    expect(app.screen, showsTextContaining('операції № 5'));
    expect(app.screen, showsTextContaining('змінено записи журналу'));
  });
  testWidgets('on a phone the open filters take the width in place of the '
      'journal; the filter button brings the journal back', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.adminAudit,
      window: WindowSize.phone,
    );
    final page = _page(app);
    // Folded on a narrow window: the journal.
    expect(page.filters, isNotShown);
    expect(page.table, isShown);
    await page.filtersToggle.touch();
    expect(page.filters, isShown);
    expect(page.filters.rect.width, greaterThan(250));
    expect(page.table, isNotShown);
    await page.filtersToggle.touch();
    expect(page.filters, isNotShown);
    expect(page.table, isShown);
  });

  // At 1280×700 the action and the object by which a change is recognized stay
  // readable beside the filters and the details: the shared minimum width of a
  // text column would cut them to «Створе…», «Заповн…», although the table
  // scrolls sideways anyway. «Показати ще» of a table wider than its space
  // stays visible, outside the horizontal scroll.
  testWidgets('1280×700: «Дія» and «Об\'єкт» are readable, «Показати ще» '
      'is in sight', (tester) async {
    JsonMap op(int id, String title, String object) => {
      ...asJsonMap(asJsonList(auditPageJson()['items']).first),
      'id': id,
      'title': title,
      'entries': [
        {
          ...asJsonMap(
            asJsonList(
              asJsonMap(asJsonList(auditPageJson()['items']).first)['entries'],
            ).first,
          ),
          'label': object,
        },
      ],
    };
    const shown = {
      'Увійшов у програму': 'Олег Петренко',
      'Заповнено демо-даними': 'ТОВ «Приклад Трейд»',
      'Змінено облікову політику': 'ТОВ «Приклад Трейд»',
      'Налаштовано організацію': 'Нарахування зарплати',
      'Створено користувача': 'Анна Коваль',
    };
    final rpc = _rpc()
      ..onValue('audit.operation.list', {
        'items': [
          for (final (i, e) in shown.entries.indexed)
            op(900 - i, e.key, e.value),
        ],
        'nextCursor': 800,
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.adminAudit,
      window: const Size(1280, 700),
    );
    final page = _page(app);
    final cut = [
      for (final c in page.table.clippedTexts())
        if (c.place.endsWith('/title') || c.place.endsWith('/objectText'))
          c.text,
    ];
    expect(page.table.columnTexts('Дія'), shown.keys);
    expect(cut, isEmpty);
    final table = page.table.rect;
    final more = page.moreButton.rect;
    expect(more.left, greaterThanOrEqualTo(table.left));
    expect(more.right, lessThanOrEqualTo(table.right));
  });

  // The screen itself does not overflow on a phone (portrait and landscape) or
  // a tablet.
  for (final window in [
    WindowSize.phone,
    WindowSize.phoneLandscape,
    WindowSize.tablet,
  ]) {
    for (final location in [AppRoutes.adminAudit]) {
      testWidgets('$location on ${window.width.toInt()}×'
          '${window.height.toInt()}', (tester) async {
        final app = await pumpApp(
          tester,
          _rpc(),
          location: location,
          window: window,
        );
        expect(app.location, location);
      });
    }
  }
}
