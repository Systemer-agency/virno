// Tests the question that `document_dialogs.dart` asks before printing: what it
// says for a new and for a changed document, and what each button answers.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/documents/document_dialogs/document_dialogs.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import 'document_dialogs_harness.dart';

void main() {
  group('askSaveBeforePrint', () {
    testWidgets('a new document: only «Записати і друкувати»', (tester) async {
      final answer = await openDialog<PrintSaveChoice>(
        tester,
        (c) => askSaveBeforePrint(c, isNew: true),
      );
      final dialog = ScreenHarness(tester).savePrintQuestion;
      expect(dialog.title, 'Записати документ перед друком?');
      expect(dialog.button(const Key('print-saved-version')), isNotShown);

      await dialog.button(const Key('print-save-and-print')).tap();
      expect(answer.value, PrintSaveChoice.save);
    });

    testWidgets('a changed posted document may print the saved version', (
      tester,
    ) async {
      final answer = await openDialog<PrintSaveChoice>(
        tester,
        (c) => askSaveBeforePrint(c, isNew: false, posted: true),
      );
      final dialog = ScreenHarness(tester).savePrintQuestion;
      expect(dialog.title, 'Записати зміни перед друком?');
      expect(dialog, showsTextContaining('буде перепроведено'));

      await dialog.button(const Key('print-saved-version')).tap();
      expect(answer.value, PrintSaveChoice.printSaved);
    });

    testWidgets('«Скасувати» cancels printing', (tester) async {
      final answer = await openDialog<PrintSaveChoice>(
        tester,
        (c) => askSaveBeforePrint(c, isNew: false),
      );
      await ScreenHarness(tester).savePrintQuestion.dismiss();
      expect(answer.closed, isTrue);
      expect(answer.value, isNull);
    });
  });
}
