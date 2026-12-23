// The pickers of core/ui/pickers/pickers.dart: a reference opens the picker of
// its kind (a catalog item, a document, an account of the chart); Esc closes it
// without a choice.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/pickers/pickers.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'pickers_harness.dart';

Future<TestApp> _pumpPage(WidgetTester tester) =>
    pumpApp(tester, standardRpc(), location: '/documents');

void main() {
  testWidgets('a catalog reference opens the catalog picker', (tester) async {
    final app = await _pumpPage(tester);
    final chosen = pickReference(
      app.screen.focusedNode!.context!,
      refType: 'counterparty',
    );
    await tester.pumpAndSettle();
    final CatalogPickerDialogHarness picker = app.screen.catalogPicker;
    expect(picker, isShown);
    expect(app.screen.has(DocumentPickerDialogHarness.kind), isFalse);
    await app.screen.keys.escape();
    expect(picker, isNotShown);
    expect(await chosen, isNull);
  });

  testWidgets('a document reference opens the document picker', (tester) async {
    final app = await _pumpPage(tester);
    final chosen = pickReference(
      app.screen.focusedNode!.context!,
      refType: 'trade.sales_invoice',
    );
    await tester.pumpAndSettle();
    final DocumentPickerDialogHarness picker = app.screen.first(
      DocumentPickerDialogHarness.kind,
    );
    expect(picker, isShown);
    expect(picker.searchField, isShown);
    await app.screen.keys.escape();
    expect(picker, isNotShown);
    expect(await chosen, isNull);
  });

  testWidgets('an account reference opens the chart of accounts', (
    tester,
  ) async {
    final app = await _pumpPage(tester);
    final chosen = pickAccount(app.screen.focusedNode!.context!);
    await tester.pumpAndSettle();
    final AccountPickerDialogHarness picker = app.screen.first(
      AccountPickerDialogHarness.kind,
    );
    expect(picker, isShown);
    expect(picker.columnTexts('Рахунок'), isNotEmpty);
    await app.screen.keys.escape();
    expect(picker, isNotShown);
    expect(await chosen, isNull);
  });

  // The cells of a picker had no columns (a row read
  // «62.03\nДіяльність…\nJ») and its search no `field:`.
  testWidgets('the identifiers of a picker: the search is field:search, a '
      'cell is grid:picker.<catalog>/<row>/<column>', (tester) async {
    final app = await _pumpPage(tester);
    final chosen = pickReference(
      app.screen.focusedNode!.context!,
      refType: 'counterparty',
    );
    await tester.pumpAndSettle();
    final picker = app.screen.catalogPicker;
    expect(picker.hasId('field:search'), isTrue);
    expect(
      picker.semanticsIds,
      containsAll([
        'grid:picker.counterparty',
        'grid:picker.counterparty/0',
        'grid:picker.counterparty/0/code',
        'grid:picker.counterparty/0/name',
        'grid:picker.counterparty/0/edrpou',
      ]),
    );
    expect(
      picker.semanticsTextOf('grid:picker.counterparty/0/name'),
      counterparties.first['name'],
    );
    await app.screen.keys.escape();
    expect(await chosen, isNull);

    final account = pickAccount(app.screen.focusedNode!.context!);
    await tester.pumpAndSettle();
    final accounts = app.screen.first(AccountPickerDialogHarness.kind);
    expect(accounts.hasId('field:search'), isTrue);
    expect(
      accounts.semanticsIds,
      containsAll([
        'grid:picker.account/0/code',
        'grid:picker.account/0/name',
        'grid:picker.account/0/kind',
        'grid:picker.account/0/subconto',
      ]),
    );
    await app.screen.keys.escape();
    expect(await account, isNull);
  });

  testWidgets('picker: the choice chips and «Показати всі»', (tester) async {
    final rpc = standardRpc()
      ..onValue('ui.prefs.get', const <String, Object?>{})
      ..on('ui.prefs.set', (_) => null)
      ..on('catalog.list', (p) {
        final all = p['choiceAll'] == true;
        return {
          'items': [if (!all) counterparties.first else ...counterparties],
          'total': all ? 2 : 1,
          'applied': [
            if (!all)
              {
                'param': '@employedIn',
                'label': 'Працює в місяці',
                'value': 'березень 2026',
                'strict': false,
              },
          ],
          'relaxed': all,
        };
      });
    final app = await pumpApp(tester, rpc);
    unawaited(
      pickCatalogItem(
        app.shell.element,
        type: 'counterparty',
        choice: (
          form: ChoiceForm.document('payroll.accrual'),
          field: 'employee',
          table: 'rows',
          org: orgId,
          date: '2026-03-31',
          values: const {'period': '2026-03'},
          row: const {},
        ),
      ),
    );
    await app.screen.settle();
    final picker = app.screen.picker;
    expect(picker.chips, ['Працює в місяці = березень 2026']);
    expect(picker.chip('@employedIn'), isShown);
    expect(picker.isShowingAll, isFalse);
    expect(picker.table.rowCount, 1);
    expect(picker.searchText, '');
    expect(picker.footerText, contains('Enter — обрати'));
    await picker.toggleShowAll();
    expect(rpc.lastParams('catalog.list')['choiceAll'], isTrue);
    expect(picker.isShowingAll, isTrue);
    expect(picker.chips, isEmpty);
    expect(picker.columnTexts('Назва'), contains('ТОВ «Альфа»'));
    await picker.dismiss();
    expect(picker, isNotShown);
  });
}
