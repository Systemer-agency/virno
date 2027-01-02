// Tests «Довідники → Аналітика»: the types of the database (Ins creates a user
// type, Enter / F2 open the list of its values) and the organization's rules on
// «На дату» (every type with the date its rule takes effect and the accounts by
// presence; F2 / Enter is «Змінити з дати», Del is «Вимкнути з дати»: a new
// edition of the rules from a date).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/analytics/analytics_api.dart';
import 'package:oblik/features/analytics/analytics_page/analytics_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../analytics_fixtures.dart';
import '../analytics_rule_dialog/analytics_rule_dialog_harness.dart';
import 'analytics_page_harness.dart';

const _type = 'Вид аналітики';
const _acts = 'Діє';
const _required = 'Обов\'язковий на';
const _allowed = 'Дозволений на';

Future<(TestApp, AnalyticsPageHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  String location = AnalyticsPage.route,
}) async {
  final app = await pumpApp(tester, rpc, location: location);
  return (app, app.harness(AnalyticsPageHarness.kind));
}

void main() {
  group('Аналітика: види', () {
    testWidgets('the types of the base, the first tab; Enter opens the list '
        'of the values of the type under the cursor', (tester) async {
      final rpc = analyticsRpc();
      final (app, page) = await _open(tester, rpc);
      expect(page.tabs.labels, ['Види аналітики', 'Правила організації']);
      expect(page.tabs.selectedLabel, 'Види аналітики');
      expect(page.column('Назва'), [
        'Об\'єкт витрат',
        'Напрям бізнесу',
        'Підрозділ',
      ]);
      await page.focusRow('Напрям бізнесу');
      await page.press(LogicalKeyboardKey.enter);
      expect(app.location, '/catalogs/analytics/$directionType');
    });

    testWidgets('Ins: the card of a new type of the user', (tester) async {
      final rpc = analyticsRpc();
      final (app, page) = await _open(tester, rpc);
      await page.press(LogicalKeyboardKey.insert);
      expect(app.location, '/catalogs/$analyticTypeCatalog/new');
    });
  });

  group('Аналітика: клавіатура', () {
    testWidgets('a type created with Ins is the selected row when the '
        'person is back from its card', (tester) async {
      final rpc = analyticsRpc();
      final (app, screen) = await _open(tester, rpc);
      await screen.press(LogicalKeyboardKey.insert);
      expect(app.location, '/catalogs/$analyticTypeCatalog/new');
      // The card saved «Канал продажу», so the list has it now.
      final list = rpc.handlerOf('catalog.list')!;
      rpc.on(
        'catalog.list',
        (p) => p['type'] == analyticTypeCatalog
            ? page([
                for (final t in [
                  ...analyticTypes,
                  {
                    ...analyticTypes[1],
                    'id': '0192f000-0000-7000-8000-0000000a0009',
                    'code': 'user.t2',
                    'name': 'Канал продажу',
                  },
                ])
                  {...t, 'type': analyticTypeCatalog},
              ])
            : list(p),
      );
      app.router.pop();
      await tester.pumpAndSettle();
      expect(app.location, AnalyticsPage.route);
      expect(screen.column('Назва').last, 'Канал продажу');
      expect(screen.table.selectedIndex, 3);
      // The keyboard is in the table: the next Ins is not lost.
      expect(screen.table.hasFocus, isTrue);
    });

    testWidgets('Alt+PgUp back to «Види аналітики»: the keyboard is in the '
        'table of the types, Ins works at once', (tester) async {
      final rpc = analyticsRpc();
      final (app, screen) = await _open(tester, rpc);
      await screen.alt(LogicalKeyboardKey.pageDown);
      await tester.pumpAndSettle();
      await screen.alt(LogicalKeyboardKey.pageUp);
      await tester.pumpAndSettle();
      expect(screen.tabs.selectedLabel, 'Види аналітики');
      expect(screen.table.hasFocus, isTrue);
      await screen.press(LogicalKeyboardKey.insert);
      expect(app.location, '/catalogs/$analyticTypeCatalog/new');
    });

    testWidgets('Alt+PgDn to «Правила організації»: the keyboard is in the '
        'table of the rules, F2 works at once', (tester) async {
      final rpc = analyticsRpc();
      final (_, screen) = await _open(tester, rpc);
      await screen.alt(LogicalKeyboardKey.pageDown);
      await tester.pumpAndSettle();
      expect(screen.tabs.selectedLabel, 'Правила організації');
      expect(screen.table.hasFocus, isTrue);
      await screen.press(LogicalKeyboardKey.f2);
      expect(screen.dialog.exists, isTrue);
    });
  });

  group('Аналітика: правила організації', () {
    testWidgets('every type with its rule on the business date: from when, '
        'the accounts by presence; a type without a rule is muted', (
      tester,
    ) async {
      final rpc = analyticsRpc();
      final (_, page) = await _open(
        tester,
        rpc,
        location: '${AnalyticsPage.route}?tab=rules',
      );
      expect(rpc.lastParams(analyticsRuleListMethod), {
        'org': analyticsOrg,
        'date': '2026-03-20',
      });
      expect(page.column(_type), [
        'Об\'єкт витрат',
        'Напрям бізнесу',
        'Підрозділ',
      ]);
      expect(page.column(_acts), [
        'з 01.01.2026',
        'з 01.03.2026',
        'не ввімкнено',
      ]);
      expect(page.column(_required), ['23, 703', '', '']);
      expect(page.column(_allowed), ['', '92', '']);
    });

    testWidgets('«На дату» before the rule of a type: the type is not on', (
      tester,
    ) async {
      final rpc = analyticsRpc();
      final (_, page) = await _open(
        tester,
        rpc,
        location: '${AnalyticsPage.route}?tab=rules',
      );
      await page.date.commitText('15.02.2026');
      expect(rpc.lastParams(analyticsRuleListMethod)['date'], '2026-02-15');
      expect(page.column(_acts), [
        'з 01.01.2026',
        'не ввімкнено',
        'не ввімкнено',
      ]);
    });

    testWidgets('F2: the rule of the type under the cursor from a date; the '
        'save writes the edition with the other rules in force then', (
      tester,
    ) async {
      final rpc = analyticsRpc();
      final (app, page) = await _open(
        tester,
        rpc,
        location: '${AnalyticsPage.route}?tab=rules',
      );
      await page.focusRow('Напрям бізнесу');
      final dialog = await page.change();
      expect(dialog.title, 'Правило «Напрям бізнесу» з дати');
      expect(dialog.validFrom.text, '20.03.2026');
      await dialog.validFrom.commitText('01.04.2026');
      await dialog.account('23').choose('Обов\'язковий');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      final sent = rpc.lastParams(analyticsRuleSetMethod);
      expect(sent['validFrom'], '2026-04-01');
      expect(sent['rules'], [
        {
          'analyticType': 'cost_object',
          'enabled': true,
          'accounts': [
            {'mask': '23', 'presence': 'REQUIRED'},
            {'mask': '703', 'presence': 'REQUIRED'},
          ],
          'derivedFromCostObject': false,
        },
        {
          'analyticType': directionType,
          'enabled': true,
          'accounts': [
            {'mask': '23', 'presence': 'REQUIRED'},
            {'mask': '92', 'presence': 'ALLOWED'},
          ],
          'defaultValue': mobileDirection,
          'derivedFromCostObject': true,
        },
      ]);
      expect(
        app.screen.snack.message,
        'Правило «Напрям бізнесу» діє з 01.04.2026',
      );
      expect(page.screen.has(AnalyticsRuleDialogHarness.kind), isFalse);
    });

    testWidgets('a closed period: the refusal stands under «Діє з» with the '
        'cursor there, not in a banner scrolled out of the long dialog', (
      tester,
    ) async {
      const locked =
          'Період закрито: дата заборони змін 31.10.2026. Документи з датою '
          '01.01.2026 змінювати не можна';
      final rpc = analyticsRpc()
        ..on(
          analyticsRuleSetMethod,
          (_) => throw RpcException(
            code: RpcErrorCode.periodLocked,
            message: locked,
            data: {
              'kind': 'PERIOD_LOCKED',
              'date': '2026-01-01',
              'lockDate': '2026-10-31',
            },
          ),
        );
      final (_, page) = await _open(
        tester,
        rpc,
        location: '${AnalyticsPage.route}?tab=rules',
      );
      await page.focusRow('Напрям бізнесу');
      final dialog = await page.change();
      await dialog.validFrom.commitText('01.01.2026');
      await dialog.account('23').choose('Обов\'язковий');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(dialog.exists, isTrue);
      expect(dialog.validFrom.errorText, locked);
      expect(dialog.validFrom.hasFocus, isTrue);
    });

    testWidgets('Del: «Вимкнути з дати» — the date only; the edition names '
        'the type switched off', (tester) async {
      final rpc = analyticsRpc();
      final (app, page) = await _open(
        tester,
        rpc,
        location: '${AnalyticsPage.route}?tab=rules',
      );
      await page.focusRow('Напрям бізнесу');
      final dialog = await page.switchOff();
      expect(dialog.title, 'Вимкнути «Напрям бізнесу» з дати');
      expect(dialog.fieldNames, ['validFrom']);
      await dialog.ctrl(LogicalKeyboardKey.enter);
      final sent = rpc.lastParams(analyticsRuleSetMethod);
      expect(sent['validFrom'], '2026-03-20');
      expect(
        [for (final r in sent['rules'] as List) (r as Map)['enabled']],
        [true, false],
      );
      expect(
        app.screen.snack.message,
        '«Напрям бізнесу» вимкнено з 20.03.2026',
      );
    });

    testWidgets('Del on a type that is not on: unavailable, with the reason', (
      tester,
    ) async {
      final rpc = analyticsRpc();
      final (_, page) = await _open(
        tester,
        rpc,
        location: '${AnalyticsPage.route}?tab=rules',
      );
      await page.focusRow('Підрозділ');
      final menu = await page.moreActions.open();
      expect(menu.canRun('markDeletion'), isFalse);
      expect(menu.reasonOf('markDeletion'), 'Вид не ввімкнено на цю дату');
    });
  });
}
