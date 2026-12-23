// Tests the keys of a table part on a Mac: outside an edit, ⌘↑ / ⌘↓ move the
// row; in the field of a cell being edited they belong to the field (the start
// / end of its text), as everywhere on a Mac. On Linux and Windows Ctrl+↑ /
// Ctrl+↓ move the row.
//
// The tests are generic: they use the made-up type of the proof tests
// (`tasting_act`).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/shell/routes.dart';

import '../../harness_core/harness.dart';
import '../../proof/proof_fixtures.dart';
import '../../support/test_app.dart';

void main() {
  Future<TestApp> open(WidgetTester tester) => pumpApp(
    tester,
    proofRpc(),
    location: AppRoutes.document(actId),
    window: const Size(1440, 900),
  );

  testWidgets(
    'on a Mac ⌘↓ / ⌘↑ move the row out of an edit; in the edited cell ⌘↑ '
    'stays the field\'s',
    (tester) async {
      final app = await open(tester);
      final marks = app.documentForm.table('marks');
      await marks.select(0, 'Критерій');
      await marks.keys.moveRowDown();
      expect(marks.currentCell.$1, 1);
      expect(marks.cell(0, 'Критерій').text, 'Смак');
      expect(marks.cell(1, 'Критерій').text, 'Аромат');
      await marks.keys.moveRowUp();
      expect(marks.currentCell.$1, 0);
      expect(marks.cell(0, 'Критерій').text, 'Аромат');

      // Ctrl+↓ on a Mac is the system's (Mission Control): the grid does
      // not move the row by it.
      await marks.keys.ctrl(LogicalKeyboardKey.arrowDown);
      expect(marks.cell(0, 'Критерій').text, 'Аромат');

      // «Бал» is a number, so its editor is a text field.
      await marks.select(0, 'Бал');
      await marks.edit();
      expect(marks.isEditing, isTrue);
      await marks.keys.chord([
        LogicalKeyboardKey.metaLeft,
      ], LogicalKeyboardKey.arrowUp);
      expect(marks.isEditing, isTrue);
      expect(marks.currentCell.$1, 0);
      expect(marks.cell(1, 'Критерій').text, 'Смак');
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  // A Mac keyboard has no Ins.
  testWidgets('on a Mac ⌥= adds a row, from the grid and from the header of '
      'the form', (tester) async {
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    final rows = marks.rowCount;
    await marks.select(0, 'Критерій');
    await marks.keys.insertRowByPair();
    expect(marks.rowCount, rows + 1);
    // The new row is right below the current one, as by Ins.
    expect(marks.currentCell, (1, 0));
    await app.documentForm.field('comment').focus();
    await app.screen.keys.insertRowByPair();
    expect(marks.rowCount, rows + 2);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('on Linux Ctrl+↓ / Ctrl+↑ move the row; ⌘ (Super) does not', (
    tester,
  ) async {
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    await marks.select(0, 'Критерій');
    await marks.keys.ctrl(LogicalKeyboardKey.arrowDown);
    expect(marks.cell(1, 'Критерій').text, 'Аромат');
    await marks.keys.ctrl(LogicalKeyboardKey.arrowUp);
    expect(marks.cell(0, 'Критерій').text, 'Аромат');
    await marks.keys.chord([
      LogicalKeyboardKey.metaLeft,
    ], LogicalKeyboardKey.arrowDown);
    expect(marks.cell(0, 'Критерій').text, 'Аромат');
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));
}
