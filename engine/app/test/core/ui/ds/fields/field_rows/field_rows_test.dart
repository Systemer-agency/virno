// Tests `DsFieldRows`, rows of fields edited in place (the balances in the
// setup wizard, custom subaccounts, the marks of a timesheet day). The keyboard
// works as in a table part: Enter goes from the last field of a row to the
// first field of the next one and never stops on the delete button; Del on a
// row asks first, with the focus on «Скасувати»; Ins adds a row and puts the
// focus into it.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

/// Rows of an account and an amount; the list of rows lives here.
class _Rows extends StatefulWidget {
  const _Rows({required this.rows, this.name, this.noteOnAmount = false});

  /// Whether to show a note under a row whose amount is not empty
  /// (`DsFieldRows.below`).
  final bool noteOnAmount;

  final List<(String, String)> rows;

  /// `DsFieldRows.name`; with it the amount is a `DsRowField`.
  final String? name;

  @override
  State<_Rows> createState() => _RowsState();
}

class _RowsState extends State<_Rows> {
  late final _rows = [
    for (final (account, amount) in widget.rows)
      (
        id: Object(),
        account: TextEditingController(text: account),
        amount: TextEditingController(text: amount),
      ),
  ];

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(DsSpace.lg),
    child: DsFieldRows(
      name: widget.name,
      rowCount: _rows.length,
      rowKey: (i) => _rows[i].id,
      cells: (_, i) => [
        SizedBox(
          width: 160,
          child: TextField(
            controller: _rows[i].account,
            textInputAction: TextInputAction.next,
            decoration: const InputDecoration(labelText: 'Рахунок'),
          ),
        ),
        SizedBox(
          width: 160,
          child: DsRowField(
            field: 'amount',
            child: TextField(
              controller: _rows[i].amount,
              textInputAction: TextInputAction.next,
              decoration: const InputDecoration(labelText: 'Сума'),
            ),
          ),
        ),
      ],
      onAdd: () => setState(
        () => _rows.add((
          id: Object(),
          account: TextEditingController(),
          amount: TextEditingController(),
        )),
      ),
      onRemove: (i) => setState(() => _rows.removeAt(i)),
      below: !widget.noteOnAmount
          ? null
          : (_, i) => _rows[i].amount.text.isEmpty
                ? null
                : Text('Під рядком ${i + 1}'),
    ),
  );

  @override
  void initState() {
    super.initState();
    // The note follows the amount as it is typed.
    if (widget.noteOnAmount) {
      for (final r in _rows) {
        r.amount.addListener(() => setState(() {}));
      }
    }
  }
}

Future<DsFieldRowsHarness> _pump(
  WidgetTester tester,
  List<(String, String)> rows, {
  String? name,
  bool noteOnAmount = false,
}) async {
  final screen = await pumpComponent(
    tester,
    _Rows(rows: rows, name: name, noteOnAmount: noteOnAmount),
  );
  return screen.first(DsFieldRowsHarness.kind);
}

void main() {
  testWidgets('Enter goes from the last field of a row to the next row, '
      'then to «Додати рядок»; the delete button is no stop', (tester) async {
    final rows = await _pump(tester, [('301', '100'), ('311', '500000')]);
    await rows.textField(0, 0).focus();
    await rows.textField(0, 0).commit();
    expect(rows.textField(0, 1).hasFocus, isTrue);
    await rows.textField(0, 1).commit();
    expect(rows.textField(1, 0).hasFocus, isTrue);
    await rows.textField(1, 0).commit();
    await rows.textField(1, 1).commit();
    expect(rows.addButton.hasFocus, isTrue);
    expect(rows.rowCount, 2);
    // Tab skips the button too
    await rows.textField(0, 1).focus();
    await rows.keys.tab();
    expect(rows.textField(1, 0).hasFocus, isTrue);
  });

  testWidgets('Del inside the text deletes a character, not the row', (
    tester,
  ) async {
    final rows = await _pump(tester, [('301', '100')]);
    await rows.textField(0, 1).focus();
    await rows.keys.home();
    await rows.deleteRow();
    expect(rows.screen.dialogCount, 0);
    expect(rows.textField(0, 1).text, '00');
    expect(rows.rowCount, 1);
  });

  testWidgets('Del at the end of a field asks; Enter refuses — «Скасувати» '
      'has the focus — and the row stays', (tester) async {
    final rows = await _pump(tester, [('301', '100'), ('311', '200')]);
    await rows.textField(0, 1).focus();
    await rows.deleteRow();
    final question = rows.screen.confirmDialog;
    expect(question.title, 'Видалити рядок?');
    expect(question.isDestructive, isTrue);
    expect(question.cancelButton.hasFocus, isTrue);
    await rows.keys.enter();
    expect(rows.screen.dialogCount, 0);
    expect(rows.rowCount, 2);
    expect(rows.focusedRow, 0);
  });

  testWidgets('a confirmed Del deletes the row; the focus goes to the row '
      'that took its place, after the last one to the row above', (
    tester,
  ) async {
    final rows = await _pump(tester, [
      ('301', '100'),
      ('311', '200'),
      ('312', '300'),
    ]);
    await rows.textField(1, 1).focus();
    await rows.deleteRow();
    await rows.screen.confirmDialog.confirm();
    expect(rows.rowCount, 2);
    expect(rows.textField(1, 0).text, '312');
    expect(rows.textField(1, 0).hasFocus, isTrue);

    await rows.keys.end();
    await rows.textField(1, 1).focus();
    await rows.deleteRow();
    await rows.screen.confirmDialog.confirm();
    expect(rows.rowCount, 1);
    expect(rows.textField(0, 0).hasFocus, isTrue);
  });

  testWidgets('Ins adds a row with the focus in its first field; so does '
      '«Додати рядок»', (tester) async {
    final rows = await _pump(tester, [('301', '100')]);
    await rows.textField(0, 0).focus();
    await rows.insertRow();
    expect(rows.rowCount, 2);
    expect(rows.textField(1, 0).hasFocus, isTrue);
    await rows.addButton.focus();
    await rows.keys.enter();
    expect(rows.rowCount, 3);
    expect(rows.textField(2, 0).hasFocus, isTrue);
    await rows.keys.insertRowByPair();
    expect(rows.rowCount, 4);
  });

  testWidgets('the delete button deletes with a click, without a question', (
    tester,
  ) async {
    final rows = await _pump(tester, [('301', '100'), ('311', '200')]);
    expect(rows.removeButton(0).tooltip, 'Видалити рядок (Del)');
    await rows.removeButton(0).tap();
    expect(rows.screen.dialogCount, 0);
    expect(rows.rowCount, 1);
    expect(rows.textField(0, 0).text, '311');
  });

  testWidgets('a field of named rows is the cell '
      '`table:<name>/<row>/field:<field>`; without a name it has no '
      'identifier', (tester) async {
    final rows = await _pump(tester, [
      ('301', '100'),
      ('311', '200'),
    ], name: 'cash');
    final cells = rows.all(DsRowFieldHarness.kind);
    expect(
      [for (final c in cells) (c.table, c.row, c.field, c.textField.text)],
      [('cash', 0, 'amount', '100'), ('cash', 1, 'amount', '200')],
    );
    expect(rows.hasId('table:cash'), isTrue);
    expect(rows.hasId('table:cash/1/field:amount'), isTrue);
    expect(rows.hasId('action:cash-remove-1'), isTrue);

    final plain = await _pump(tester, [('301', '100')]);
    final cell = plain.first(DsRowFieldHarness.kind);
    expect((cell.table, cell.row), (null, null));
    expect(plain.semanticsIds.where((id) => id.startsWith('table:')), isEmpty);
  });

  // A warning that appears under a foreign-currency balance with the first
  // digit of «Сума у валюті» must not rebuild the row: the field would lose the
  // focus and the next digits («1000» would become «1»).
  testWidgets('a note that comes under a row while its field is typed in '
      'keeps the focus and every digit in the field', (tester) async {
    final rows = await _pump(tester, [('312', '')], noteOnAmount: true);
    final amount = rows.textField(0, 1);
    await amount.focus();
    await rows.keys.typeText('1000');
    expect(rows.screen, showsText('Під рядком 1'));
    expect(rows.textField(0, 1).hasFocus, isTrue);
    expect(rows.textField(0, 1).text, '1000');
  });
}
