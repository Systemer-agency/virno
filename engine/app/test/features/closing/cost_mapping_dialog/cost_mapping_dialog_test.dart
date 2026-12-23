// Tests the dialog of a «Відповідність витрат класу 8» row effective from a
// date (`CostMappingDialog`, `costs.mapping.set`). A new row names an expense
// item and/or a division, plus a cost address (the account and the types of
// analytics the organization keeps on it). «Змінити з дати» keeps the key and
// changes the address; «Припинити дію з дати» writes the record without an
// address. The client rejects a row with neither an item nor a division before
// calling the server. Field errors from the server appear under the fields, and
// a closed-period error above them.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/closing/cost_mapping_api.dart';
import 'package:oblik/features/closing/cost_mapping_dialog/cost_mapping_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import '../cost_mapping_fixtures.dart';
import 'cost_mapping_dialog_harness.dart';

Future<DialogAnswer<CostMappingRow>> _open(
  WidgetTester tester,
  FakeRpc rpc,
  CostMappingEdit edit, {
  CostMappingRow? row,
}) => openDialog<CostMappingRow>(
  tester,
  (c) => showCostMappingDialog(
    c,
    org: costMappingOrg,
    edit: edit,
    today: '2026-03-20',
    row: row,
  ),
  rpc: rpc,
);

CostMappingDialogHarness _dialog(WidgetTester tester) =>
    ScreenHarness(tester).first(CostMappingDialogHarness.kind);

/// The row «Оренда офісу» / «Адміністрація» → 92.
const _rentRow = CostMappingRow(
  expenseItem: rentItem,
  division: adminDivision,
  account: '92',
  validFrom: '2026-01-01',
  expenseItemName: 'Оренда офісу',
  divisionName: 'Адміністрація',
);

void main() {
  group('Відповідність витрат класу 8: рядок з дати', () {
    testWidgets('a new row: the item from the list, the account typed, '
        'Ctrl+Enter writes it from the date', (tester) async {
      final rpc = costMappingRpc();
      final answer = await _open(tester, rpc, CostMappingEdit.create);
      final dialog = _dialog(tester);
      expect(dialog.title, 'Відповідність витрат класу 8: новий рядок');
      expect(dialog.validFrom.text, '20.03.2026');
      expect(dialog.validFrom.isRequired, isTrue);
      expect(dialog.expenseItem.isReadOnly, isFalse);
      expect(dialog.division.isReadOnly, isFalse);
      await dialog.chooseRef('expenseItem', 'оренд', 'Оренда офісу');
      await dialog.chooseRef(
        'expense.account',
        '92',
        '92 Адміністративні витрати',
      );
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams(costMappingSetMethod), {
        'org': costMappingOrg,
        'validFrom': '2026-03-20',
        'expenseItem': rentItem,
        'expense': {'account': '92'},
      });
      expect(answer.value?.account, '92');
    });

    testWidgets('the fields and their choice are those of the register: '
        'the account list asks for what a row takes', (tester) async {
      final rpc = costMappingRpc();
      await _open(tester, rpc, CostMappingEdit.create);
      final dialog = _dialog(tester);
      expect(dialog.expenseItem.label, contains('Стаття витрат'));
      expect(dialog.account.isRequired, isTrue);
      await dialog.chooseRef(
        'expense.account',
        '92',
        '92 Адміністративні витрати',
      );
      // The server lists only the subaccounts under 23, 91–94 by the choice of
      // the field the register declares (`register:cost_mapping`).
      final choice = rpc.lastParams('meta.accounts')['choice'] as Map?;
      expect(choice?['form'], 'register:cost_mapping');
      expect(choice?['field'], 'expense.account');
      expect(choice?['org'], costMappingOrg);
      expect(choice?['date'], '2026-03-20');
    });

    testWidgets('the address: «Проєкт» is offered on 93, the account the '
        'rules keep it on, and written with the account', (tester) async {
      final rpc = costMappingRpc();
      await _open(tester, rpc, CostMappingEdit.create);
      final dialog = _dialog(tester);
      await dialog.chooseRef('expenseItem', 'оренд', 'Оренда офісу');
      await dialog.chooseRef(
        'expense.account',
        '92',
        '92 Адміністративні витрати',
      );
      // The rules keep «Проєкт» on 93 alone: no field on 92.
      expect(dialog.hasField('expense.analytics.$projectType'), isFalse);
      await dialog.chooseRef('expense.account', '93', '93 Витрати на збут');
      expect(dialog.hasField('expense.analytics.$projectType'), isTrue);
      expect(dialog.addressValue(projectType).label, contains('Проєкт'));
      await dialog.chooseRef('expense.analytics.$projectType', 'киш', 'Кишеня');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams(costMappingSetMethod), {
        'org': costMappingOrg,
        'validFrom': '2026-03-20',
        'expenseItem': rentItem,
        'expense': {
          'account': '93',
          'analytics': {projectType: pocketProject},
        },
      });
    });

    testWidgets('a group of expense items is offered and written: the row '
        'acts for every item of the group', (tester) async {
      final rpc = costMappingRpc();
      await _open(tester, rpc, CostMappingEdit.create);
      final dialog = _dialog(tester);
      await dialog.chooseRef('expenseItem', 'офісу', 'Витрати офісу');
      final choice = rpc.lastParams('catalog.list')['choice'] as Map?;
      expect(choice?['form'], 'register:cost_mapping');
      expect(choice?['field'], 'expenseItem');
      await dialog.chooseRef(
        'expense.account',
        '92',
        '92 Адміністративні витрати',
      );
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams(costMappingSetMethod), {
        'org': costMappingOrg,
        'validFrom': '2026-03-20',
        'expenseItem': officeGroup,
        'expense': {'account': '92'},
      });
    });

    testWidgets('neither an item nor a division: refused before the call, '
        'the message under «Стаття витрат»', (tester) async {
      final rpc = costMappingRpc();
      final answer = await _open(tester, rpc, CostMappingEdit.create);
      final dialog = _dialog(tester);
      await dialog.chooseRef(
        'expense.account',
        '92',
        '92 Адміністративні витрати',
      );
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.count(costMappingSetMethod), 0);
      expect(
        dialog.expenseItem.errorText,
        'Укажіть статтю витрат, підрозділ або обидва',
      );
      expect(answer.closed, isFalse);
    });

    testWidgets('«Змінити з дати»: the item and the division stay, the '
        'account is offered to change, «Діє з» — today', (tester) async {
      final rpc = costMappingRpc();
      await _open(tester, rpc, CostMappingEdit.change, row: _rentRow);
      final dialog = _dialog(tester);
      expect(dialog.title, 'Змінити з дати');
      expect(dialog.expenseItem.isReadOnly, isTrue);
      expect(dialog.expenseItem.text, 'Оренда офісу');
      expect(dialog.division.isReadOnly, isTrue);
      expect(dialog.division.text, 'Адміністрація');
      // The account of the row. The dialog knows its name only if the chart has
      // already been read, as it has been when the dialog opens from the page.
      expect(dialog.account.value, '92');
      expect(dialog.validFrom.text, '20.03.2026');
      await dialog.chooseRef('expense.account', '93', '93 Витрати на збут');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams(costMappingSetMethod), {
        'org': costMappingOrg,
        'validFrom': '2026-03-20',
        'expenseItem': rentItem,
        'division': adminDivision,
        'expense': {'account': '93'},
      });
    });

    testWidgets('«Припинити дію з дати»: no account, the record without one '
        'ends the row', (tester) async {
      final rpc = costMappingRpc();
      final answer = await _open(
        tester,
        rpc,
        CostMappingEdit.end,
        row: _rentRow,
      );
      final dialog = _dialog(tester);
      expect(dialog.title, 'Припинити дію з дати');
      expect(dialog.hasField('expense.account'), isFalse);
      expect(dialog.saveButton.text, contains('Припинити дію'));
      await dialog.validFrom.commitText('01.04.2026');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams(costMappingSetMethod), {
        'org': costMappingOrg,
        'validFrom': '2026-04-01',
        'expenseItem': rentItem,
        'division': adminDivision,
      });
      expect(answer.value?.ended, isTrue);
    });

    testWidgets('the field errors of the server stand under their fields, '
        'all at once; the dialog stays', (tester) async {
      final rpc = costMappingRpc()
        ..onError(
          costMappingSetMethod,
          RpcException(
            code: RpcErrorCode.validation,
            message: 'Помилка валідації',
            data: {
              'kind': 'VALIDATION',
              'messages': [
                {
                  'field': 'expense.account',
                  'message':
                      'Витрати класу 8 списуються на 23, 91, 92, 93 або 94 '
                      '(Інструкція № 291, клас 8)',
                },
                {
                  'field': 'expenseItem',
                  'message': 'Такого елемента немає в довіднику статей витрат',
                },
              ],
            },
          ),
        );
      final answer = await _open(
        tester,
        rpc,
        CostMappingEdit.change,
        row: _rentRow,
      );
      final dialog = _dialog(tester);
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(
        dialog.account.errorText,
        'Витрати класу 8 списуються на 23, 91, 92, 93 або 94 '
        '(Інструкція № 291, клас 8)',
      );
      expect(
        dialog.expenseItem.errorText,
        'Такого елемента немає в довіднику статей витрат',
      );
      expect(answer.closed, isFalse);
    });

    testWidgets('a date in a closed period: the message of the server above '
        'the fields', (tester) async {
      final rpc = costMappingRpc()
        ..onError(
          costMappingSetMethod,
          const RpcException(
            code: RpcErrorCode.periodLocked,
            message: 'Період до 31.03.2026 закрито',
          ),
        );
      final answer = await _open(
        tester,
        rpc,
        CostMappingEdit.end,
        row: _rentRow,
      );
      final dialog = _dialog(tester);
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(
        dialog.banner,
        showsTextContaining('Період до 31.03.2026 закрито'),
      );
      expect(answer.closed, isFalse);
    });
  });
}
