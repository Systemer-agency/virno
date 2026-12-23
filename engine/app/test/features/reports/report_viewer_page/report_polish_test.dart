import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/reports/report_prefs.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../report_list_page/report_list_page_harness.dart';

FakeRpc _rpc() => standardRpc()..onValue('report.run', trialBalanceResult);

const _session = {'session.period': '2026-03'};

void main() {
  group('favourites', () {
    testWidgets('the star marks a report, favourites come first and persist', (
      tester,
    ) async {
      final app = await pumpApp(tester, _rpc(), location: '/reports');
      final list = app.harness(ReportListPageHarness.kind);
      // Default order: by module, then label.
      final before = list.rowTop('Залишки товарів');
      expect(list.rowTop('Картка рахунку') < before, isTrue);
      await list.toggleStar('inventory.stock_balance');
      expect(jsonDecode(app.store.getString(ReportStoreKeys.favourites)!), [
        'inventory.stock_balance',
      ]);
      expect(
        list.rowTop('Залишки товарів') < list.rowTop('Картка рахунку'),
        isTrue,
      );
      expect(app.screen, showsText('Обране (1)'));

      await list.onlyFavourites.toggle();
      expect(list.table, showsText('Залишки товарів'));
      expect(list.table, hidesText('Картка рахунку'));

      // Removing the star in the filtered list leaves nothing.
      await list.toggleStar('inventory.stock_balance');
      expect(app.screen, showsTextContaining('Обраних звітів немає'));
    });

    testWidgets('Ctrl+D toggles the selected report', (tester) async {
      final app = await pumpApp(tester, _rpc(), location: '/reports');
      final keys = app.screen.keys;
      // First row (selected): Бухгалтерський облік / Картка рахунку.
      await keys.ctrl(LogicalKeyboardKey.keyD);
      expect(jsonDecode(app.store.getString(ReportStoreKeys.favourites)!), [
        'account_card',
      ]);
      await keys.ctrl(LogicalKeyboardKey.keyD);
      expect(
        jsonDecode(app.store.getString(ReportStoreKeys.favourites)!),
        isEmpty,
      );
    });

    testWidgets('the viewer toggles the favourite of the open report', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/reports/trial_balance',
      );
      final report = app.harness(ReportViewerHarness.kind);
      expect(app.screen, showsTooltip('Додати до обраного'));
      await report.favouriteButton.tap();
      expect(app.screen, showsText('Звіт додано до обраного'));
      expect(app.screen, showsTooltip('Вилучити з обраного'));
      expect(jsonDecode(app.store.getString(ReportStoreKeys.favourites)!), [
        'trial_balance',
      ]);
    });
  });

  group('saved parameter variants', () {
    testWidgets('save the current parameters and apply them later', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/trial_balance?account=281&showSubaccounts=false',
      );
      final report = app.harness(ReportViewerHarness.kind);
      final dialog = await report.openSaveVariant();
      expect(dialog, isShown);
      final save = dialog.saveButton;
      expect(save.look, ButtonLook.filled);
      expect(save.isEnabled, isFalse);
      await dialog.nameField.enterText(' Товари ');
      await save.tap();
      expect(app.screen, showsText('Варіант «Товари» збережено'));
      final stored = jsonDecode(app.store.getString(ReportStoreKeys.variants)!);
      expect(stored, {
        'trial_balance': [
          {
            'name': 'Товари',
            'params': {'account': '281', 'showSubaccounts': false},
            'withInterval': false,
          },
        ],
      });

      // Another period, default parameters: apply the variant.
      app.router.go('/reports');
      await tester.pumpAndSettle();
      await app.screen.buttonWithTooltip('Наступний місяць').tap();
      app.router.go('/reports/trial_balance');
      await tester.pumpAndSettle();
      expect(app.screen, showsText('Варіанти (1)'));
      await app.harness(ReportViewerHarness.kind).applyVariant('Товари');
      expect(rpc.lastParams('report.run'), {
        'code': 'trial_balance',
        'params': {
          'org': orgId,
          'from': '2026-04-01',
          'to': '2026-04-30',
          'account': '281',
          'showSubaccounts': false,
        },
      });
    });

    testWidgets('a variant with its interval and a replacing save', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/trial_balance?from=2026-01-01&account=36',
        store: {
          ..._session,
          ReportStoreKeys.variants: jsonEncode({
            'trial_balance': [
              {
                'name': 'Покупці',
                'params': {'account': '361'},
              },
            ],
          }),
        },
      );
      final report = app.harness(ReportViewerHarness.kind);
      final dialog = await report.openSaveVariant();
      await dialog.nameField.enterText('покупці');
      expect(app.screen, showsText('Варіант з такою назвою буде замінено'));
      expect(app.screen, showsText('Замінити'));
      await dialog.toggleInterval();
      await dialog.save();
      final stored =
          jsonDecode(app.store.getString(ReportStoreKeys.variants)!) as Map;
      expect(stored['trial_balance'], [
        {
          'name': 'покупці',
          'params': {
            'from': '2026-01-01',
            'to': '2026-03-31',
            'account': '36',
            'showSubaccounts': true,
          },
          'withInterval': true,
        },
      ]);

      app.router.go('/reports');
      await tester.pumpAndSettle();
      app.router.go('/reports/trial_balance');
      await tester.pumpAndSettle();
      final menu = await app.harness(ReportViewerHarness.kind).openVariants();
      expect(app.screen, showsText('з періодом'));
      await menu.choose(const Key('variant-покупці'));
      expect(rpc.lastParams('report.run'), {
        'code': 'trial_balance',
        'params': {
          'org': orgId,
          'from': '2026-01-01',
          'to': '2026-03-31',
          'account': '36',
          'showSubaccounts': true,
        },
      });
      // The parameter editors show the applied values.
      expect(app.screen, showsText('01.01.2026'));
    });

    testWidgets('variants are deleted in the manage dialog', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/reports/trial_balance',
        store: {
          ..._session,
          ReportStoreKeys.variants: jsonEncode({
            'trial_balance': [
              {
                'name': 'Каса',
                'params': {'account': '30'},
              },
              {
                'name': 'Банк',
                'params': {'account': '31'},
              },
            ],
          }),
        },
      );
      final report = app.harness(ReportViewerHarness.kind);
      final dialog = await report.openManageVariants();
      expect(dialog, isShown);
      await dialog.delete('Каса');
      expect(dialog, hidesText('Каса'));
      expect(dialog, showsText('Банк'));
      expect(dialog.dismissButton.label, 'Закрити');
      await dialog.dismiss();
      expect(app.screen, showsText('Варіанти (1)'));
      final stored =
          jsonDecode(app.store.getString(ReportStoreKeys.variants)!) as Map;
      expect(
        (stored['trial_balance'] as List).single,
        containsPair('name', 'Банк'),
      );
    });
  });

  group('print layout', () {
    testWidgets('«Друк таблиці з екрана» opens a paper preview of the report', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/reports/trial_balance?run=1',
      );
      final report = app.harness(ReportViewerHarness.kind);
      final menu = await report.openPdfMenu();
      final printItem = menu.item(const Key('report-print'));
      expect(printItem.isEnabled, isTrue);
      await printItem.tap();
      final page = report.printPreview.sheet;
      expect(page, isShown);
      expect(app.screen, showsText('Друк: Оборотно-сальдова відомість'));
      expect(page, showsText('ТОВ «Приклад Трейд»'));
      expect(page, showsText('01.03.2026–31.03.2026'));
      expect(page, showsText('За субрахунками: Так'));
      expect(page, showsText('281'));
      expect(page, showsText('Разом'));
      expect(page, showsText('2 640,00'));
      // Portrait A4 is 794 logical pixels wide; landscape 1123.
      expect(page.size.width, 794);
      await report.printPreview.toggleLandscape();
      expect(page.size.width, 1123);

      await app.screen.keys.escape();
      expect(page, isNotShown);
      expect(report.runButton, isShown);
    });

    testWidgets('printing is unavailable before the report is formed', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/reports/trial_balance',
      );
      final report = app.harness(ReportViewerHarness.kind);
      for (final button in [report.pdfButton, report.pdfMenuButton]) {
        expect(button.look, ButtonLook.outlined, reason: '$button');
        expect(button.isEnabled, isFalse, reason: '$button');
      }
      await app.screen.keys.printForm();
      expect(report.printPreview.sheet, isNotShown);
    });

    testWidgets('without server print forms Ctrl+P opens the on-screen '
        'preview, collapsed groups stay collapsed', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/reports/trial_balance?run=1',
      );
      final report = app.harness(ReportViewerHarness.kind);
      await report.table.toggle('0');
      await app.screen.keys.printForm();
      final page = report.printPreview.sheet;
      expect(page, isShown);
      expect(page, showsText('28'));
      expect(page, hidesText('281'));
    });
  });
}
