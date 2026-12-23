// Tests «Відповідність витрат класу 8» (menu «Закриття» → «Довідники», the
// dated information register `cost_mapping`): the rows in force on «На дату»,
// with the names of their items and divisions, and every change with «Усі
// зміни». Ins adds a row, F2 / Enter is «Змінити з дати», Del is «Припинити дію
// з дати». After a record is written, the list is read again.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/closing/cost_mapping_api.dart';
import 'package:oblik/features/closing/cost_mapping_page/cost_mapping_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/test_app.dart';
import '../cost_mapping_dialog/cost_mapping_dialog_harness.dart';
import '../cost_mapping_fixtures.dart';
import 'cost_mapping_page_harness.dart';

const _item = 'Стаття витрат';
const _division = 'Підрозділ (центр витрат)';
const _account = 'Рахунок витрат';
const _analytics = 'Аналітика';
const _from = 'Діє з';

Future<(TestApp, CostMappingPageHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  final app = await pumpApp(tester, rpc, location: CostMappingPage.route);
  return (app, app.harness(CostMappingPageHarness.kind));
}

void main() {
  group('Відповідність витрат класу 8', () {
    testWidgets('the rows in force today, with the names of the items and '
        'the divisions; an empty one reads «будь-яка» / «будь-який»', (
      tester,
    ) async {
      final rpc = costMappingRpc();
      final (_, page) = await _open(tester, rpc);
      expect(rpc.lastParams(costMappingListMethod), {
        'org': costMappingOrg,
        'date': '2026-03-20',
      });
      expect(page.table.columns, [
        _item,
        _division,
        _account,
        _analytics,
        _from,
      ]);
      expect(page.date.text, '20.03.2026');
      expect(page.history.isChecked, isFalse);
      expect(page.hint, contains('Діє найточніший рядок'));
      // «Реклама» stopped acting from 01.03: not in force
      expect(page.column(_item), ['Оренда офісу', anyExpenseItem]);
      expect(page.column(_division), [anyDivision, 'Магазин на Подолі']);
      expect(page.column(_account), [
        '93 Витрати на збут',
        '93 Витрати на збут',
      ]);
      // The address values are shown by name.
      expect(page.column(_analytics), ['Кишеня', '']);
      expect(page.column(_from), ['01.03.2026', '01.02.2026']);
    });

    testWidgets('«На дату» shows the rows in force on that date', (
      tester,
    ) async {
      final rpc = costMappingRpc();
      final (_, page) = await _open(tester, rpc);
      await page.date.commitText('15.02.2026');
      expect(rpc.lastParams(costMappingListMethod), {
        'org': costMappingOrg,
        'date': '2026-02-15',
      });
      expect(page.column(_item), ['Оренда офісу', 'Реклама', anyExpenseItem]);
      expect(page.column(_account), [
        '92 Адміністративні витрати',
        '93 Витрати на збут',
        '93 Витрати на збут',
      ]);
    });

    testWidgets('«Усі зміни» asks for every record: each change with its '
        'date, an ended row reads «— не діє»; the table sorts', (tester) async {
      final rpc = costMappingRpc();
      final (_, page) = await _open(tester, rpc);
      await page.history.toggle();
      expect(rpc.lastParams(costMappingListMethod), {'org': costMappingOrg});
      expect(page.column(_item), [
        'Оренда офісу',
        'Оренда офісу',
        'Реклама',
        'Реклама',
        anyExpenseItem,
      ]);
      expect(page.column(_account), [
        '92 Адміністративні витрати',
        '93 Витрати на збут',
        '93 Витрати на збут',
        endedAccount,
        '93 Витрати на збут',
      ]);
      expect(page.column(_from), [
        '01.01.2026',
        '01.03.2026',
        '01.01.2026',
        '01.03.2026',
        '01.02.2026',
      ]);
      // An ended record is not ended again.
      await page.focusRow(endedAccount);
      expect(page.action('markDeletion').isEnabled, isFalse);

      await page.table.sortBy(_from);
      expect(page.column(_from), [
        '01.01.2026',
        '01.01.2026',
        '01.02.2026',
        '01.03.2026',
        '01.03.2026',
      ]);
    });

    testWidgets('Ins: a new row from the keyboard; the record is written and '
        'the list read again', (tester) async {
      final rpc = costMappingRpc();
      final (app, page) = await _open(tester, rpc);
      await page.focusRow('Оренда офісу');
      final dialog = await page.create();
      expect(dialog.title, 'Відповідність витрат класу 8: новий рядок');
      await dialog.chooseRef('expenseItem', 'рекл', 'Реклама');
      await dialog.chooseRef('division', 'адмін', 'Адміністрація');
      await dialog.chooseRef(
        'expense.account',
        '92',
        '92 Адміністративні витрати',
      );
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams(costMappingSetMethod), {
        'org': costMappingOrg,
        'validFrom': '2026-03-20',
        'expenseItem': adsItem,
        'division': adminDivision,
        'expense': {'account': '92'},
      });
      expect(app.screen.has(CostMappingDialogHarness.kind), isFalse);
      expect(app.screen.snack.message, contains('Рядок записано'));
      expect(page.column(_item), ['Оренда офісу', 'Реклама', anyExpenseItem]);
      expect(page.column(_division), [
        anyDivision,
        'Адміністрація',
        'Магазин на Подолі',
      ]);
    });

    testWidgets('F2 and Enter: «Змінити з дати» of the row under the cursor, '
        'its item and division fixed, its address offered', (tester) async {
      final rpc = costMappingRpc();
      final (_, page) = await _open(tester, rpc);
      await page.focusRow('Оренда офісу');
      var dialog = await page.change();
      expect(dialog.title, 'Змінити з дати');
      expect(dialog.expenseItem.text, 'Оренда офісу');
      expect(dialog.expenseItem.isReadOnly, isTrue);
      expect(dialog.division.text, '');
      expect(dialog.division.isReadOnly, isTrue);
      expect(dialog.account.text, '93 Витрати на збут');
      // The row's address value is shown by name.
      expect(dialog.addressValue(projectType).text, 'Кишеня');
      expect(dialog.validFrom.text, '20.03.2026');
      await dialog.press(LogicalKeyboardKey.escape);
      expect(page.screen.has(CostMappingDialogHarness.kind), isFalse);

      await page.focusRow('Магазин на Подолі');
      dialog = await page.changeByEnter();
      expect(dialog.division.text, 'Магазин на Подолі');
      await dialog.validFrom.commitText('01.04.2026');
      await dialog.chooseRef(
        'expense.account',
        '91',
        '91 Загальновиробничі витрати',
      );
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams(costMappingSetMethod), {
        'org': costMappingOrg,
        'validFrom': '2026-04-01',
        'division': shopDivision,
        'expense': {'account': '91'},
      });
    });

    testWidgets('Del: «Припинити дію з дати» writes the record without an '
        'account; the row is no longer in force', (tester) async {
      final rpc = costMappingRpc();
      final (app, page) = await _open(tester, rpc);
      await page.focusRow('Магазин на Подолі');
      final dialog = await page.end();
      expect(dialog.title, 'Припинити дію з дати');
      expect(dialog.hasField('expense.account'), isFalse);
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams(costMappingSetMethod), {
        'org': costMappingOrg,
        'validFrom': '2026-03-20',
        'division': shopDivision,
      });
      expect(app.screen.snack.message, 'Рядок не діє з 20.03.2026');
      expect(page.column(_item), ['Оренда офісу']);
    });
  });
}
