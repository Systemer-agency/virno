// Tests the editor of a single matrix cell on its own: one line of fields per
// row of the cell, read-only details stay read-only, the same value twice is
// rejected, a single-value cell has no «Додати», and a read-only cell only
// displays.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/matrix_grid/matrix_cell_dialog/matrix_cell_dialog.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';

const _shift = FieldMeta(
  name: 'shift',
  label: 'Зміна',
  kind: FieldKind.enum_,
  enumValues: [
    EnumValue(value: 'DAY', label: 'Денна'),
    EnumValue(value: 'NIGHT', label: 'Нічна'),
  ],
);
const _hours = FieldMeta(
  name: 'hours',
  label: 'Годин',
  kind: FieldKind.decimal,
);
const _extra = FieldMeta(
  name: 'extra',
  label: 'Доплата',
  kind: FieldKind.decimal,
  readOnly: true,
);

Future<DialogAnswer<List<JsonMap>>> _open(
  WidgetTester tester, {
  List<JsonMap> entries = const [
    {'shift': 'DAY', 'hours': '8', 'extra': '0'},
  ],
  bool multiple = true,
  bool readOnly = false,
  List<Map<String, String>> errors = const [],
}) => openDialog<List<JsonMap>>(
  tester,
  (c) => showMatrixCellDialog(
    c,
    title: 'Склад №1: 02.02.2026',
    fields: const [_shift, _hours, _extra],
    entries: entries,
    errors: errors,
    multiple: multiple,
    readOnly: readOnly,
  ),
);

void main() {
  testWidgets('a line per row of the cell; «Додати» and «Готово»', (
    tester,
  ) async {
    final answer = await _open(tester);
    final dialog = ScreenHarness(tester).first(MatrixCellDialogHarness.kind);
    expect(dialog.title, 'Склад №1: 02.02.2026');
    expect(dialog.field(0, 'shift').text, 'Денна');
    expect(dialog.field(0, 'hours').text, '8');
    expect(dialog.field(0, 'extra').isReadOnly, isTrue);

    await dialog.addButton.tap();
    expect(dialog.lines.rowCount, 2);
    await dialog.field(1, 'shift').choose('Нічна');
    await dialog.field(1, 'hours').enterText('4');
    await dialog.okButton.tap();
    expect(answer.value, [
      {'shift': 'DAY', 'hours': '8', 'extra': '0'},
      {'shift': 'NIGHT', 'hours': '4'},
    ]);
  });

  testWidgets('the same value twice is refused', (tester) async {
    final answer = await _open(tester);
    final dialog = ScreenHarness(tester).first(MatrixCellDialogHarness.kind);
    await dialog.addButton.tap();
    await dialog.field(1, 'shift').choose('Денна');
    await dialog.okButton.tap();
    expect(answer.closed, isFalse);
    expect(dialog, showsText('«Зміна» «DAY» уже є в цій клітинці'));
  });

  testWidgets('a cell of one value: one line even when empty, no «Додати»', (
    tester,
  ) async {
    final answer = await _open(tester, entries: const [], multiple: false);
    final dialog = ScreenHarness(tester).first(MatrixCellDialogHarness.kind);
    expect(dialog.canAdd, isFalse);
    expect(dialog.lines.rowCount, 1);
    await dialog.field(0, 'shift').choose('Нічна');
    await dialog.okButton.tap();
    expect(answer.value, [
      {'shift': 'NIGHT'},
    ]);
  });

  testWidgets('a read-only cell only shows', (tester) async {
    await _open(tester, readOnly: true);
    final dialog = ScreenHarness(tester).first(MatrixCellDialogHarness.kind);
    expect(dialog.okButton.exists, isFalse);
    expect(dialog.canAdd, isFalse);
    expect(dialog.field(0, 'hours').isReadOnly, isTrue);
  });

  testWidgets('an error of a row of the cell stands under its field and '
      'stays with its row when another is added', (tester) async {
    await _open(
      tester,
      entries: const [
        {'shift': 'DAY', 'hours': '8'},
        {'shift': 'NIGHT', 'hours': '30'},
      ],
      errors: const [
        {},
        {'hours': 'Не більше 24 годин'},
      ],
    );
    final dialog = ScreenHarness(tester).first(MatrixCellDialogHarness.kind);
    expect(dialog.fieldError(1, 'hours'), 'Не більше 24 годин');
    expect(dialog.fieldError(1, 'shift'), isNull);
    expect(dialog.fieldError(0, 'hours'), isNull);
    await dialog.addButton.tap();
    expect(dialog.fieldError(1, 'hours'), 'Не більше 24 годин');
    expect(dialog.fieldError(2, 'hours'), isNull);
  });
}
