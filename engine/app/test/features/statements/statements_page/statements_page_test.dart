import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/features/statements/statements_models.dart';
import 'package:oblik/features/statements/statements_page/statements_page.dart';

import 'statements_page_harness.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_sections.dart';
import '../../../support/permits.dart';
import '../../../support/test_app.dart';

JsonMap _line(
  String code,
  String label,
  Map<String, String> exact,
  Map<String, String> presented, {
  int level = 0,
}) => {
  'code': code,
  'label': label,
  'kind': 'ACCOUNTS',
  'level': level,
  'bracket': false,
  'exact': exact,
  'presented': presented,
};

/// `statements.package.get` of a small enterprise for 2026 (the shape of the
/// server response, values chosen by hand).
JsonMap _package({
  bool approvable = true,
  List<String> blocking = const [],
  JsonMap? snapshot,
  List<JsonMap> balanceDiagnostics = const [],
}) => {
  'org': orgId,
  'period': {'from': '2026-01-01', 'to': '2026-12-31'},
  'framework': 'SMALL',
  'forms': [
    {
      'form': '1-м',
      'edition': '2026.1',
      'title': 'Баланс',
      'kind': 'BALANCE',
      'unit': 'тис. грн з одним десятковим знаком',
      'columns': [
        {'key': 'begin', 'label': 'На початок звітного року'},
        {'key': 'end', 'label': 'На кінець звітного періоду'},
      ],
      'lines': [
        {'code': '', 'label': 'АКТИВ', 'kind': 'HEADER', 'level': 0},
        _line(
          '1195',
          'Усього за розділом II',
          {'begin': '0.00', 'end': '1569400.00'},
          {'begin': '0.0', 'end': '1569.4'},
        ),
        _line(
          '1300',
          'Баланс',
          {'begin': '0.00', 'end': '1785400.00'},
          {'begin': '0.0', 'end': '1785.4'},
        ),
      ],
      'diagnostics': balanceDiagnostics,
    },
    {
      'form': '2-м',
      'edition': '2026.1',
      'title': 'Звіт про фінансові результати',
      'kind': 'INCOME',
      'columns': [
        {'key': 'current', 'label': 'За звітний період'},
        {'key': 'previous', 'label': 'За аналогічний період попереднього року'},
      ],
      'lines': [
        _line(
          '2000',
          'Чистий дохід від реалізації продукції (товарів, робіт, послуг)',
          {'current': '960000.00', 'previous': '0.00'},
          {'current': '960.0', 'previous': '0.0'},
        ),
      ],
      'diagnostics': <Object?>[],
    },
  ],
  'controls': [
    {
      'id': 'X1',
      'label': 'рядок 1300 активу дорівнює рядку 1900 пасиву',
      'ok': true,
      'severity': 'ERROR',
      'message': 'Контроль X1 — виконано',
    },
  ],
  'diagnostics': <Object?>[],
  'approvable': approvable,
  'blocking': blocking,
  'snapshot': snapshot,
};

FakeRpc _rpc({JsonMap? package}) => standardRpc()
  ..onValue('statements.package.get', package ?? _package())
  ..onValue('statements.comparatives.get', <Object?>[])
  ..onValue('statements.approval.list', {'runs': <Object?>[]})
  ..onValue('statements.category.get', {
    'computation': {
      'year': 2026,
      'indicators': {
        'assets': '1785400.00',
        'revenue': '0',
        'employees': 4,
        'rate': '47.0635',
      },
      'assetsSource': 'LEDGER',
      'revenueSource': 'MISSING',
      'employeesSource': 'PAYROLL',
      'result': {
        'byAssets': 'MICRO',
        'byRevenue': 'MICRO',
        'byEmployees': 'MICRO',
        'category': 'MICRO',
      },
      'category': 'MICRO',
      'notes': [
        {
          'code': 'statements.category_indicator_unknown',
          'message': 'Показник «чистий дохід» за 2025 рік відсутній в обліку',
        },
      ],
    },
    'category': 'MICRO',
    'framework': 'MICRO',
    'recorded': null,
    'assetsEur': '37935.98',
    'revenueEur': '0',
    'rate': '47.0635',
  });

void main() {
  group('periods and values', () {
    test('the screen opens on the last quarter end of the working month', () {
      expect(defaultStatementsEnd(Period(2026, 3)), '2026-03-31');
      expect(defaultStatementsEnd(Period(2026, 11)), '2026-09-30');
      expect(defaultStatementsEnd(Period(2026, 12)), '2026-12-31');
      // In January and February, the annual statements of the previous year are
      // the default.
      expect(defaultStatementsEnd(Period(2026, 2)), '2025-12-31');
      expect(statementPeriodLabel('2026-06-30'), 'Півріччя 2026');
      expect(statementPeriodLabel('2026-12-31'), '2026 рік');
    });

    test('typed comparatives become lines of setComparatives', () {
      final p = StatementsPackage.fromJson(_package(), to: '2026-12-31');
      final balance = p.form('1-м')!;
      expect(balance.comparativeColumn, 'begin');
      expect(p.form('2-м')!.comparativeColumn, 'previous');
      final r = comparativeLines(balance, {'1195': '1 569 400,5', '1300': ''});
      expect(r.errors, isEmpty);
      expect(r.lines, [
        {'line': '1195', 'exact': '1569400.50'},
      ]);
      expect(comparativeLines(balance, {'1300': '12,345'}).errors, [
        'Рядок 1300: введіть суму в гривнях, наприклад 1250,50',
      ]);
    });

    test('«Звітність» links the screen for a legal entity only (the '
        'processor statements.packageScreen of the server)', () {
      List<String?> routes(String profile) => [
        for (final s in visibleOnly(recordedSections(profile)))
          if (SectionInfo.fromJson(s) case final section
              when section.code == 'reporting')
            for (final i in section.items) i.route,
      ];
      expect(routes('trade'), contains('/statements'));
      expect(routes('fop'), isNot(contains('/statements')));
    });
  });

  testWidgets('the set of forms, controls and the approval', (tester) async {
    final rpc = _rpc()..onValue('statements.approve', {'id': 'run-1'});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31',
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(rpc.lastParams('statements.package.get'), {
      'org': orgId,
      'to': '2026-12-31',
    });
    expect(
      app.screen,
      showsText(
        'Склад звітності: мале підприємство: ф. № 1-м, 2-м '
        '(НП(С)БО 25, додаток 1)',
      ),
    );
    expect(app.screen, showsText('Форма № 1-м «Баланс»'));
    expect(app.screen, showsText('Усі 1 виконано'));
    expect(app.screen, showsText('Звітність за 2026 рік ще не затверджено'));
    final dialog = await page.openApprove();
    await dialog.confirmButton.tap();
    expect(rpc.lastParams('statements.approve'), {
      'org': orgId,
      'to': '2026-12-31',
    });
    expect(
      app.screen,
      showsText('Фінансову звітність за 2026 рік затверджено'),
    );
  });

  // The node of «Період: …» must not be the whole page; otherwise
  // `getByRole('button', {name: …})` of the driver finds the page, and a screen
  // reader reads the title as the label of the button.
  testWidgets('«Період: …» is a button node of its own, the page is not a '
      'button', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/statements?to=2026-12-31',
    );
    final page = app.harness(StatementsPageHarness.kind);
    const period = StatementsPageHarness.periodId;
    expect(page.semanticsIsButton(period), isTrue);
    expect(page.semanticsTextOf(period), 'Звітний період\nПеріод: 2026 рік');
    const frame = StatementsPageHarness.pageId;
    expect(app.screen.semanticsIsButton(frame), isFalse);
    expect(
      app.screen.semanticsTextOf(frame),
      'Фінансова звітність\nТОВ «Приклад Трейд» • 2026 рік',
    );
  });

  testWidgets('Ctrl+Shift+F5 right after opening asks the server again '
      '(w3-verify: the page had no refresh)', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31',
    );
    final before = rpc.count('statements.package.get');
    await app.screen.keys.refresh();
    expect(rpc.count('statements.package.get'), before + 1);
  });

  testWidgets('errors block the approval; a repeated approval needs a reason', (
    tester,
  ) async {
    final rpc = _rpc(
      package: _package(
        approvable: false,
        blocking: ['Баланс не збалансовано: 1300 ≠ 1900 на 1 250,00 грн'],
      ),
    );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31',
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(
      app.screen,
      showsText('• Баланс не збалансовано: 1300 ≠ 1900 на 1 250,00 грн'),
    );
    final button = page.approveButton;
    expect(button.label, 'Затвердити звітність');
    expect(button.look, ButtonLook.filled);
    expect(button.isEnabled, isFalse);
  });

  testWidgets('a repeated approval needs a reason', (tester) async {
    final rpc = _rpc(
      package: _package(
        snapshot: {
          'id': 'run-1',
          'status': 'STALE',
          'createdAt': '2027-02-10T09:00:00Z',
          'reason': '',
        },
      ),
    )..onValue('statements.approve', {'id': 'run-2'});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31',
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(
      app.screen,
      showsTextContaining('Дані змінилися після затвердження'),
    );
    final dialog = await page.openApprove();
    // Without the reason the approval is refused under its field.
    await dialog.confirmButton.tap();
    expect(rpc.count('statements.approve'), 0);
    expect(dialog.reason.errorText, isNotNull);
    await dialog.reason.enterText('Виправлено амортизацію грудня');
    await dialog.confirmButton.tap();
    expect(rpc.lastParams('statements.approve'), {
      'org': orgId,
      'to': '2026-12-31',
      'reason': 'Виправлено амортизацію грудня',
    });
  });

  testWidgets('comparatives are a form of input: Enter from «Форма» goes to '
      'the first line, past «Імпортувати»; the buttons come after the lines', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/statements?to=2026-12-31&tab=comparatives',
    );
    final page = app.harness(StatementsPageHarness.kind);
    await page.comparativesForm.focus();
    await app.screen.keys.enter();
    expect(page.importComparativesButton.hasFocus, isFalse);
    expect(app.screen.focusedFieldName, startsWith('line'));
    await page.comparativesForm.focus();
    await app.screen.keys.tab();
    expect(page.importComparativesButton.hasFocus, isFalse);
    expect(app.screen.focusedFieldName, startsWith('line'));
  });

  // The lines below the window were not built yet (a lazy list),
  // so Tab from the last line seen left the lines for «Імпорт XML J09…».
  testWidgets('Tab goes through every line of a long form, never back to '
      '«Імпорт»', (tester) async {
    final package = _package();
    final balance = asJsonMap(asJsonList(package['forms']).first);
    final codes = [for (var i = 0; i < 40; i++) '${1000 + i}'];
    balance['lines'] = [
      for (final c in codes)
        _line(
          c,
          'Стаття $c',
          {'begin': '0.00', 'end': '1.00'},
          {'begin': '0.0', 'end': '0.0'},
        ),
    ];
    final app = await pumpApp(
      tester,
      _rpc(package: package),
      location: '/statements?to=2026-12-31&tab=comparatives',
    );
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final page = app.harness(StatementsPageHarness.kind);
    await page.comparativesForm.focus();
    for (final c in codes) {
      await app.screen.keys.tab();
      expect(page.importComparativesButton.hasFocus, isFalse, reason: c);
      expect(app.screen.focusedFieldName, 'line$c');
    }
  });

  // On 390×844 the amounts of fixed width left «Стаття» a letter a line.
  testWidgets('on a phone the comparatives keep the article readable and '
      'scroll sideways', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/statements?to=2026-12-31&tab=comparatives',
      window: WindowSize.phone,
    );
    final page = app.harness(StatementsPageHarness.kind);
    final article = page.textRect('Усього за розділом II');
    expect(
      page.textRect('1195').left - article.left,
      greaterThanOrEqualTo(200),
    );
    expect(article.height, lessThan(3 * DsSize.gridRow));
    expect(page.comparative('1195'), isShown);
  });

  // On a phone the table of category criteria keeps the width of its words and
  // scrolls sideways; otherwise its four columns would break «Мікропідпр /
  // иємство» mid-word. Wider windows are unchanged.
  for (final (window, scrolls) in [
    (WindowSize.phone, true),
    (const Size(1280, 700), false),
  ]) {
    testWidgets('${window.width.toInt()} px: the criteria of the category '
        '${scrolls ? 'scroll sideways, ' : ''}a word a line', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/statements?to=2026-12-31&tab=category',
        window: window,
        // The test font is twice as wide as that of the program.
        foldedMenu: !scrolls,
      );
      final page = app.harness(StatementsPageHarness.kind);
      if (scrolls) {
        // The criteria are under the fields, a screen down.
        await page.swipe(const Offset(0, -400));
      }
      final table = page.categoryCriteria.rect;
      expect(table.width > window.width, scrolls);
      expect(table.right <= window.width, !scrolls);
      expect(
        page.textRect('Мікропідприємство').height,
        lessThan(DsSize.gridRow),
      );
    });
  }

  testWidgets('comparatives are typed by line and imported from XML', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('statements.comparatives.set', <Object?>[])
      ..onValue('statements.comparatives.import', {
        'form': 'J0901107',
        'periodYear': 2025,
        'periodMonth': 12,
        'lines': 54,
      });
    final xml = Uint8List.fromList(utf8.encode('<DECLAR/>'));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31&tab=comparatives',
      overrides: [
        statementsXmlPickerProvider.overrideWithValue(
          () async => (name: 'J0901107.xml', bytes: xml),
        ),
      ],
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(app.screen, showsText('Графа: На початок звітного року'));
    await page.comparative('1195').enterText('1 569 400,00');
    await page.comparative('1300').enterText('1785400');
    await page.saveComparativesButton.tap();
    expect(rpc.lastParams('statements.comparatives.set'), {
      'org': orgId,
      'form': '1-м',
      'year': 2026,
      'column': 'begin',
      'edition': '2026.1',
      'lines': [
        {'line': '1195', 'exact': '1569400.00'},
        {'line': '1300', 'exact': '1785400.00'},
      ],
    });

    // Let the snack bar of the save go away first.
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    await page.importComparativesButton.tap();
    expect(rpc.lastParams('statements.comparatives.import'), {
      'org': orgId,
      'base64': base64Encode(xml),
    });
    expect(
      app.screen,
      showsText(
        'Імпортовано з «J0901107.xml»: форма J0901107, 2025 рік, 54 рядки',
      ),
    );
  });

  testWidgets('comparatives saved while the page goes: the page opened '
      'again reads them anew', (tester) async {
    // The response to the save arrives after the page has been left (Ctrl+K,
    // the menu, an address), as it can over a network.
    final hold = Completer<void>();
    final rpc = _rpc()
      ..on('statements.comparatives.set', (_) async {
        await hold.future;
        return <Object?>[];
      });
    const location = '/statements?to=2026-12-31&tab=comparatives';
    final app = await pumpApp(tester, rpc, location: location);
    final page = app.harness(StatementsPageHarness.kind);
    await page.comparative('1195').enterText('1 569 400,00');
    // The action shows its progress until the answer: frames only.
    HarnessSettle.framesOnly();
    await page.saveComparativesButton.tap();
    expect(rpc.count('statements.comparatives.set'), 1);
    app.router.go('/settings');
    await app.screen.settle();
    final reads = rpc.count('statements.comparatives.get');
    hold.complete();
    HarnessSettle.reset();
    await app.screen.settle();
    expect(app.location, startsWith('/settings'));
    // The comparatives belong to the session: the tab that has gone still drops
    // the ones it had, so the page opened again asks the server.
    app.router.go(location);
    await app.screen.settle();
    expect(rpc.count('statements.comparatives.get'), greaterThan(reads));
  });

  testWidgets('a comparative saved stays in its field, Ctrl+S saves and a '
      'second save keeps it', (tester) async {
    // The server stores what it was sent and answers with it; a read of
    // `statements.comparatives.get` may still be the one from before the save.
    final kept = <JsonMap>[];
    final rpc = _rpc()
      ..on('statements.comparatives.set', (params) async {
        kept
          ..clear()
          ..addAll([
            for (final l in params['lines'] as List)
              {
                'form': params['form'],
                'edition': '2026.1',
                'year': 2026,
                'month': 0,
                'column': 'begin',
                'line': (l as Map)['line'],
                'exact': l['exact'],
                'source': 'manual',
              },
          ]);
        return kept;
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31&tab=comparatives',
    );
    final page = app.harness(StatementsPageHarness.kind);
    await page.comparative('1195').commitText('400000');
    expect(page.comparative('1195').text, contains('400'));
    await page.comparative('1195').keys.save();
    expect(rpc.count('statements.comparatives.set'), 1);
    expect(rpc.lastParams('statements.comparatives.set')['lines'], [
      {'line': '1195', 'exact': '400000.00'},
    ]);
    // The field shows what the server keeps.
    expect(page.comparative('1195').text, contains('400'));
    // A second save without changes sends the line again, so nothing is removed
    // on the server.
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    await page.saveComparativesButton.tap();
    expect(rpc.count('statements.comparatives.set'), 2);
    expect(rpc.lastParams('statements.comparatives.set')['lines'], [
      {'line': '1195', 'exact': '400000.00'},
    ]);
    expect(page.comparative('1195').text, contains('400'));
  });

  testWidgets('comparatives not saved ask before the page goes; the other '
      'tab keeps them', (tester) async {
    final rpc = _rpc();
    const location = '/statements?to=2026-12-31&tab=comparatives';
    final app = await pumpApp(tester, rpc, location: location);
    final page = app.harness(StatementsPageHarness.kind);
    await page.comparative('1300').commitText('91000');
    // Another tab and back: the typed value is still there.
    await page.tab('category').tap();
    await page.tab('comparatives').tap();
    expect(page.comparative('1300').text, contains('91'));
    // Leaving through the side menu or Ctrl+K, the page asks first.
    app.router.go('/settings');
    await app.screen.settle();
    final question = app.harness(UnsavedChangesDialogHarness.kind);
    expect(question.prefix, 'comparatives-unsaved');
    await question.stay();
    expect(app.location, startsWith('/statements'));
    app.router.go('/settings');
    await app.screen.settle();
    await app.harness(UnsavedChangesDialogHarness.kind).discard();
    expect(app.location, startsWith('/settings'));
    expect(rpc.count('statements.comparatives.set'), 0);
  });

  testWidgets('a rounding residual is corrected by ±1 with the reason', (
    tester,
  ) async {
    final rpc = _rpc(
      package: _package(
        balanceDiagnostics: [
          {
            'severity': 'WARNING',
            'code': 'statements.rounding_residual',
            'message':
                'форма № 1-м (видання 2026.1): різницю округлення рядка 1195 '
                '(1 од.) не вдалося розподілити між його складовими',
          },
        ],
      ),
    )..onValue('statements.roundingAdjustment.set', <Object?>[]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31&tab=rounding',
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(
      app.screen,
      showsTextContaining('не вдалося розподілити між його складовими'),
    );
    await page.roundingLine('1-м').choose('1195 Усього за розділом II');
    await page.roundingSubmitButton.tap();
    // Without a reason nothing is sent.
    expect(rpc.count('statements.roundingAdjustment.set'), 0);
    await page.roundingReason.enterText(
      'Різниця округлення підсумку розділу II',
    );
    await page.roundingSubmitButton.tap();
    expect(rpc.lastParams('statements.roundingAdjustment.set'), {
      'org': orgId,
      'form': '1-м',
      'to': '2026-12-31',
      'column': 'begin',
      'line': '1195',
      'delta': 1,
      'reason': 'Різниця округлення підсумку розділу II',
    });
  });

  testWidgets('without the right the comparatives are not written: '
      '«Записати» and «Імпорт» say why', (tester) async {
    final noRun = refusalOf('Запуск', 'обробки «Фінансова звітність»');
    final rpc = _rpc();
    refuseMethods(rpc, {
      'statements.comparatives.set': noRun,
      'statements.comparatives.import': noRun,
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31&tab=comparatives',
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(page.saveComparativesButton.isEnabled, isFalse);
    expect(page.saveComparativesButton.tooltip, contains(noRun));
    expect(page.importComparativesButton.isEnabled, isFalse);
    expect(page.importComparativesButton.tooltip, contains(noRun));
    expect(rpc.count('statements.comparatives.set'), 0);
  });

  testWidgets('without the right «Записати категорію» is disabled with the '
      'reason of the server', (tester) async {
    final noRun = refusalOf('Запуск', 'обробки «Фінансова звітність»');
    final rpc = _rpc();
    refuseMethods(rpc, {'statements.category.set': noRun});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31&tab=category',
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(page.recordCategoryButton.isEnabled, isFalse);
    expect(page.recordCategoryButton.tooltip, contains(noRun));
    expect(rpc.count('statements.category.set'), 0);
  });

  testWidgets('the category is computed and recorded', (tester) async {
    final rpc = _rpc()
      ..onValue('statements.category.set', {
        'year': 2026,
        'category': 'MICRO',
        'source': 'AUTO',
        'reason': '',
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31&tab=category',
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(app.screen, showsText('Розрахована категорія: Мікропідприємство'));
    expect(app.screen, showsText('з модуля «Зарплата»'));
    // The computation notes reach the accountant.
    expect(page.categoryNotes.codes, ['statements.category_indicator_unknown']);
    await page.categoryRevenue.enterText('960 000,00');
    await page.recordCategoryButton.tap();
    expect(rpc.lastParams('statements.category.set'), {
      'org': orgId,
      'year': 2026,
      'revenue': '960000.00',
    });
  });

  // A category tab opened first by its address must not wait for the whole
  // year's package, which would leave it empty for ten seconds.
  testWidgets('the category does not wait for the package and does not ask '
      'for it; the tab of the package says what is being counted', (
    tester,
  ) async {
    final package = Completer<Object?>();
    final rpc = _rpc()..on('statements.package.get', (_) => package.future);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31&tab=category',
    );
    expect(app.screen, showsText('Розрахована категорія: Мікропідприємство'));
    expect(rpc.count('statements.package.get'), 0);
    final page = app.harness(StatementsPageHarness.kind);
    // The waiting line keeps moving until the package arrives.
    HarnessSettle.framesOnly();
    final tab = page.tab('package');
    await tab.ensureVisible();
    await tab.tap();
    await tester.pump(DsDuration.loadingDelay);
    expect(app.screen, showsTextContaining('Рахуємо форми'));
    package.complete(_package());
    HarnessSettle.reset();
    await app.screen.settle();
    expect(app.screen, showsText('Форма № 1-м «Баланс»'));
    expect(app.screen, isNot(showsTextContaining('Рахуємо форми')));
  });

  testWidgets('approved statements are marked as filed', (tester) async {
    final rpc = _rpc()
      ..onValue('statements.approval.list', {
        'runs': [
          {
            'id': 'run-1',
            'periodType': 5,
            'periodMonth': 12,
            'periodYear': 2026,
            'framework': 'SMALL',
            'status': 'APPROVED',
            'createdAt': '2027-02-10T09:00:00Z',
            'reason': '',
            'forms': ['1-м', '2-м'],
          },
        ],
      })
      ..onValue('statements.approval.setStatus', {
        'id': 'run-1',
        'status': 'FILED',
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31&tab=history',
    );
    final page = app.harness(StatementsPageHarness.kind);
    expect(app.screen, showsText('2026 рік'));
    expect(app.screen, showsText('Затверджено'));
    await page.markFiledButton.tap();
    expect(rpc.lastParams('statements.approval.setStatus'), {
      'id': 'run-1',
      'status': 'FILED',
    });
  });

  testWidgets('a ФОП does not make financial statements', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements',
      store: const {
        'session.period': '2026-03',
        'session.organization': org2Id,
      },
    );
    expect(app.screen, showsTextContaining('фінансової звітності не складає'));
    expect(rpc.count('statements.package.get'), 0);
  });

  testWidgets('the menu of the period opens on the period shown, '
      'highlighted; ↑ Enter picks the one before (KB2)', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/statements?to=2026-12-31',
    );
    final page = app.harness(StatementsPageHarness.kind);
    final menu = await page.openPeriod();
    expect(app.screen.arrowMenu.currentText, '2026 рік');
    expect(app.screen.arrowMenu.hasFocusOnCurrent, isTrue);
    await menu.keys.arrowUp();
    await menu.keys.enter();
    expect(menu.isOpen, isFalse);
    expect(page.periodButton, showsText('Період: 9 місяців 2026'));
    expect(rpc.lastParams('statements.package.get'), {
      'org': orgId,
      'to': '2026-09-30',
    });
  });
}
