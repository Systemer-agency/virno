// Tests a finger in a tabular section. In touch mode:
// * one tap on a cell opens its editor: the list under a reference cell with
//   «…» beside it (the picker), the menu of an enum, the text editor of a
//   number with the screen keyboard of digits;
// * «next» on the screen keyboard commits the cell and opens the next one,
//   whether it arrives as the Enter key (a browser) or only as a text input
//   action;
// * a tap on «№» makes the row current without an editor, and the row buttons
//   of the form act on that row; a row button pressed while a cell is being
//   edited takes the typed value with the row;
// * the labels of the cell buttons name no shortcuts.
// The mouse and the keys are unaffected: a click only selects.
//
// The type is made up (`tasting_act` of the proof tests; no module of the
// program has it), and the same behaviour holds for a table part that a module
// turns from a matrix into rows through the slot `documentForm`.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/shell/routes.dart';

import '../../harness_core/harness.dart';
import '../../proof/proof_fixtures.dart';
import '../../support/fake_rpc.dart';
import '../../support/test_app.dart';

/// «Оцінки комісії» of the act with a date and a month column too.
JsonMap _marksWithDates() => {
  ...marksTable(),
  'fields': [
    ...asJsonList(marksTable()['fields']),
    fieldOf('tastedOn', 'Дата', 'DATE'),
    fieldOf('lot', 'Партія', 'PERIOD'),
  ],
};

Future<(TestApp, DocumentFormHarness)> _open(
  WidgetTester tester, {
  FakeRpc? rpc,
  List<ClientModule>? modules,
}) async {
  final app = await pumpApp(
    tester,
    rpc ?? proofRpc(),
    location: AppRoutes.document(actId),
    window: WindowSize.tabletLandscape,
    modules: modules,
  );
  return (app, app.documentForm);
}

JsonMap _sentRow(FakeRpc rpc, String table, int row) {
  final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
  return asJsonMap(asJsonList(asJsonMap(sent['tables'])[table])[row]);
}

void main() {
  testWidgets('a tap of a reference cell: the list under it and «…»; a row '
      'of the list fills the cell; the mouse only selects', (tester) async {
    final rpc = proofRpc();
    final (app, form) = await _open(tester, rpc: rpc);
    final marks = form.table('marks');

    // The mouse and the keys as they were: a click selects, no editor.
    await marks.select(1, 'Сорт');
    expect(marks.currentCell, (1, 0));
    expect(marks.isEditing, isFalse);
    expect(marks.pickButton, isNotShown);
    // A double click edits, and a reference shows no «…».
    await marks.cell(1, 'Бал').doubleTap();
    expect(marks.isEditing, isTrue);
    expect(marks.editorKeyboardAction, isNull);
    await marks.cancelEdit();
    expect(marks.isEditing, isFalse);

    await marks.touchCell(2, 'Сорт');
    expect(app.harness(InputModeScopeHarness.kind).mode, InputMode.touch);
    expect(marks.currentCell, (2, 0));
    expect(marks.isEditing, isTrue);
    expect(marks.editorText, '', reason: 'an empty search: the whole list');
    await app.screen.awaitRefSuggest();
    expect(marks.suggest.rows, ['Мерло', 'Рислінг', 'Сапераві']);
    // «…» beside the cell is a separate node, and the cell gives its value.
    expect(marks.pickButton, isShown);
    expect(marks.pickButton.tooltip, 'Вибрати');
    expect(marks.hasId('action:cell-pick'), isTrue);

    await marks.suggest.clickRow('Сапераві');
    expect(marks.isEditing, isFalse);
    expect(marks.cell(2, 'Сорт').text, 'Сапераві');
    expect(_sentRow(rpc, 'marks', 2)['variety'], sapereviId);
    expect(marks.semanticsTextOf('table:marks/2/field:variety'), 'Сапераві');
    // The cursor moves on to the next cell, as after a choice made with the
    // keys.
    expect(marks.currentColumn, 'Критерій');

    // A mouse click brings back the desktop mode: it only selects.
    await marks.cell(0, 'Бал').click();
    expect(app.harness(InputModeScopeHarness.kind).mode, InputMode.pointer);
    expect(marks.isEditing, isFalse);
    expect(marks.pickButton, isNotShown);
  });

  testWidgets('«…» of a reference cell opens the picker: on the value of '
      'the cell, or with the text typed in it', (tester) async {
    final rpc = proofRpc();
    final (app, form) = await _open(tester, rpc: rpc);
    final marks = form.table('marks');

    await marks.touchCell(0, 'Сорт');
    await app.screen.awaitRefSuggest();
    await marks.pickButton.touch();
    final picker = app.screen.picker;
    expect(picker, isShown);
    expect(picker.searchText, '', reason: 'opened on the value of the cell');
    expect(marks.isSuggesting, isFalse);
    await picker.table.rowWithText('Рислінг').touch();
    expect(marks.cell(0, 'Сорт').text, 'Рислінг');
    expect(_sentRow(rpc, 'marks', 0)['variety'], rieslingId);

    // The search typed in the cell goes to the picker, as with F4 in the list.
    await marks.touchCell(1, 'Сорт');
    await marks.editor.enterText('сап');
    await app.screen.awaitRefSuggest();
    expect(marks.suggest.rows, ['Сапераві']);
    await marks.pickButton.touch();
    expect(app.screen.picker.searchText, 'сап');
    await app.screen.picker.table.rowWithText('Сапераві').touch();
    expect(marks.cell(1, 'Сорт').text, 'Сапераві');
  });

  testWidgets('a tap of an enum cell opens its menu; of a number — the '
      'editor with digits on the screen keyboard', (tester) async {
    final rpc = proofRpc();
    final (app, form) = await _open(tester, rpc: rpc);
    final marks = form.table('marks');

    await marks.touchCell(2, 'Критерій');
    expect(marks.isEnumMenuOpen, isTrue);
    await marks.chooseEnum('TASTE');
    expect(marks.cell(2, 'Критерій').text, 'Смак');

    await marks.touchCell(0, 'Бал');
    expect(marks.isEditing, isTrue);
    expect(marks.editorValue.text, '8');
    expect(
      marks.editorValue.selection.end - marks.editorValue.selection.start,
      1,
      reason: 'the value selected, as F2: a digit replaces it',
    );
    expect(
      marks.editorKeyboard,
      const TextInputType.numberWithOptions(signed: true),
    );
    expect(marks.editorKeyboardAction, TextInputAction.next);
    await marks.editor.enterText('10');
    // A tap on another cell commits the edit.
    await marks.touchCell(1, 'Бал');
    expect(marks.cell(0, 'Бал').text, '10');
    expect(_sentRow(rpc, 'marks', 0)['score'], 10);
    expect(marks.isEditing, isTrue);
    expect(marks.currentCell, (1, 2));
  });

  testWidgets('«next» of the screen keyboard commits the cell and opens the '
      'next one: as the key Enter and as an action of the text input', (
    tester,
  ) async {
    final rpc = proofRpc();
    final (app, form) = await _open(tester, rpc: rpc);
    await form.showTable('costs');
    final costs = form.table('costs');

    await costs.touchCell(0, 'Стаття');
    expect(costs.editorKeyboard, TextInputType.text);
    await costs.editor.enterText('Вода');
    // The keyboard of an app build sends only the action, no key.
    await costs.screenKeyboardNext();
    expect(costs.cell(0, 'Стаття').text, 'Вода');
    expect(costs.isEditing, isTrue);
    expect(costs.currentColumn, 'Сума *');
    expect(costs.editorHasInput, isTrue);
    expect(
      costs.editorKeyboard,
      const TextInputType.numberWithOptions(decimal: true, signed: true),
    );
    await costs.editor.enterText('120');
    // A browser sends the Enter key and the text input action in the same task,
    // which is one step, not two.
    await costs.screenKeyboardEnter();
    expect(_sentRow(rpc, 'costs', 0)['amount'], '120.00');
    expect(costs.cell(0, 'Сума').text, '120,00');
    expect(costs.currentCell, (1, 0), reason: 'one cell on, not two');
    expect(costs.isEditing, isTrue);
    expect(costs.editorText, 'Сир');
    expect(costs.editorHasInput, isTrue);
  });

  testWidgets('a tap of «№» makes the row current without an editor; the '
      'row buttons act on it, and take a typed value with the row', (
    tester,
  ) async {
    final rpc = proofRpc();
    final (app, form) = await _open(tester, rpc: rpc);
    final marks = form.table('marks');

    await marks.touchRowNumber(1);
    expect(marks.currentCell.$1, 1);
    expect(marks.isEditing, isFalse);
    await form.removeRowButton.touch();
    expect(marks.rowCount, 2);
    expect(marks.columnTexts('Бал'), ['8', '7']);

    // A finger keeps the editor while pressing a row button, so the typed value
    // goes with the copied row.
    await marks.touchCell(1, 'Бал');
    await marks.editor.enterText('4');
    await form.copyRowButton.touch();
    expect(marks.isEditing, isFalse);
    expect(marks.columnTexts('Бал'), ['8', '4', '4']);
    expect(marks.currentCell, (2, 2));

    // The mouse: a click on «№» selects the whole row for copying and makes it
    // current in the same column, without an editor.
    await marks.rowNumber(0).click();
    expect(marks.currentCell, (0, 2));
    expect(marks.isEditing, isFalse);
    expect(marks.cellInRange(0, 'Сорт'), isTrue);
  }, skip: tableLayoutOnly);

  testWidgets('the buttons of a date and a month cell carry no key for a '
      'finger; their editor asks for digits', (tester) async {
    final rpc = proofRpc(meta: tastingMeta(tables: [_marksWithDates()]));
    final (app, form) = await _open(tester, rpc: rpc);
    final marks = form.table('marks');

    await marks.select(0, 'Дата');
    expect(marks.calendarButton.tooltip, 'Календар (F4)');
    await marks.select(0, 'Партія');
    expect(marks.calendarButton.tooltip, 'Вибрати місяць (F4)');

    await marks.touchCell(0, 'Дата');
    expect(marks.calendarButton.tooltip, 'Календар');
    expect(marks.editorKeyboard, TextInputType.number);
    await marks.editor.enterText('14032026');
    await marks.touchCell(0, 'Партія');
    expect(marks.cell(0, 'Дата').text, '14.03.2026');
    expect(marks.calendarButton.tooltip, 'Вибрати місяць');
    expect(marks.editorKeyboard, TextInputType.number);
  });
}
