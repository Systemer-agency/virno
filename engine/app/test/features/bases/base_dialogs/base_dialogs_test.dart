import 'package:flutter/services.dart';
// The dialogs of `base_dialogs.dart`: a dangerous action is enabled only once
// the name of the database is typed (case and spaces aside); the name of a
// database is required and short.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/validation/validation_errors.dart';
import 'package:oblik/features/bases/base_dialogs/base_dialogs.dart';

import '../../../core/ui/ds/dialogs/confirm_phrase/confirm_phrase_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import 'base_dialogs_harness.dart';

ConfirmByNameDialogHarness _confirm(WidgetTester tester) =>
    ScreenHarness(tester).confirmByNameDialog;

void main() {
  group('ConfirmByNameDialog', () {
    Future<DialogAnswer<String>> open(WidgetTester tester) =>
        openDialog<String>(
          tester,
          (c) => showAppDialog<String>(
            c,
            builder: (_) => const ConfirmByNameDialog(
              title: 'Видалити базу?',
              name: 'Демо ТОВ',
              action: 'Видалити',
              message: ['Базу буде видалено з диска.'],
            ),
          ),
        );

    testWidgets('the action waits for the base name', (tester) async {
      final answer = await open(tester);
      final dialog = _confirm(tester);
      expect(dialog.title, 'Видалити базу?');
      expect(dialog, showsText('Базу буде видалено з диска.'));
      expect(dialog.phrase.lead, 'Щоб підтвердити, введіть назву бази:');
      expect(dialog.phrase.phrase, 'Демо ТОВ');
      expect(dialog.actionButton.isEnabled, isFalse);

      await dialog.typeName('Демо');
      expect(dialog.actionButton.isEnabled, isFalse);

      await dialog.typeName('  демо тов ');
      expect(dialog.actionButton.isEnabled, isTrue);
      await dialog.run();
      expect(answer.closed, isTrue);
      expect(answer.value, '  демо тов ');
    });

    testWidgets('Ctrl+Enter confirms once the name matches', (tester) async {
      final answer = await open(tester);
      final dialog = _confirm(tester);
      await dialog.typeName('Демо');
      await dialog.keys.submit();
      expect(answer.closed, isFalse);
      await dialog.typeName('Демо ТОВ');
      await dialog.keys.submit();
      expect(answer.value, 'Демо ТОВ');
    });

    testWidgets('Enter in the name field confirms once the name matches', (
      tester,
    ) async {
      final answer = await open(tester);
      final dialog = _confirm(tester);
      await dialog.typeName('Демо');
      await dialog.nameField.commit();
      expect(answer.closed, isFalse);
      expect(dialog.nameField.hasFocus, isTrue);
      await dialog.typeName('Демо ТОВ');
      await dialog.nameField.commit();
      expect(answer.value, 'Демо ТОВ');
    });

    testWidgets(
      'the name is copied, pasted and confirmed without the mouse: Tab, Enter on «Копіювати», Ctrl+V, Enter',
      (tester) async {
        final clipboard = ClipboardFake(tester);
        final answer = await open(tester);
        final dialog = _confirm(tester);
        expect(dialog.nameField.hasFocus, isTrue);
        await dialog.keys.tab();
        expect(dialog.phrase.copyButton.hasFocus, isTrue);
        await dialog.keys.press(LogicalKeyboardKey.enter);
        expect(clipboard.copied, ['Демо ТОВ']);
        expect(ScreenHarness(tester), showsText('Назву скопійовано'));
        // The focus is back in the name, so the paste goes there.
        expect(dialog.nameField.hasFocus, isTrue);
        await dialog.keys.ctrl(LogicalKeyboardKey.keyV);
        expect(dialog.nameField.text, 'Демо ТОВ');
        expect(dialog.actionButton.isEnabled, isTrue);
        await dialog.nameField.commit();
        expect(answer.value, 'Демо ТОВ');
      },
    );

    testWidgets('Esc closes without an answer', (tester) async {
      final answer = await open(tester);
      await _confirm(tester).close();
      expect(answer.closed, isTrue);
      expect(answer.value, isNull);
    });
  });

  group('showBaseNameDialog', () {
    testWidgets('starts from the initial name and returns it trimmed', (
      tester,
    ) async {
      final answer = await openDialog<String>(
        tester,
        (c) => showBaseNameDialog(
          c,
          title: 'Перейменувати базу',
          initial: 'Демо',
          action: 'Перейменувати',
        ),
      );
      final dialog = ScreenHarness(tester).baseNameDialog;
      expect(dialog.title, 'Перейменувати базу');
      expect(dialog.name.text, 'Демо');
      // The suggested name is selected: typing replaces it (not «Моє
      // підприємствоМій ТОВ»).
      expect(
        dialog.name.selection,
        const TextSelection(baseOffset: 0, extentOffset: 4),
      );
      // The key of the main button is in its label, as in every form.
      expect(dialog.okButton.label, 'Перейменувати (Ctrl+Enter)');

      await dialog.name.enterText('  Моя база  ');
      await dialog.ok();
      expect(answer.value, 'Моя база');
    });

    testWidgets('Enter in the name creates', (tester) async {
      final answer = await openDialog<String>(
        tester,
        (c) => showBaseNameDialog(
          c,
          title: 'Нова база для підприємства',
          action: 'Створити й продовжити',
        ),
      );
      final dialog = ScreenHarness(tester).baseNameDialog;
      await dialog.name.commitText('Піксель Лаб');
      expect(answer.value, 'Піксель Лаб');
    });

    testWidgets('an empty name is refused', (tester) async {
      final answer = await openDialog<String>(
        tester,
        (c) => showBaseNameDialog(c, title: 'Нова база'),
      );
      final dialog = ScreenHarness(tester).baseNameDialog;
      await dialog.ok();
      expect(dialog.name.errorText, 'Вкажіть назву бази');
      expect(answer.closed, isFalse);
    });
  });

  group('base names', () {
    const taken = ['Демо: ТОВ «Приклад Трейд» (торгівля)', 'Моя тестова ТОВ'];

    test('one name ignoring case and spaces (registry::name_key)', () {
      expect(baseNameKey('  моя   ТЕСТОВА тов '), 'моя тестова тов');
      expect(baseNameTaken(' моя тестова  тов', taken), isTrue);
      expect(baseNameTaken('Моя тестова ТОВ 2', taken), isFalse);
    });

    test('a suggested name is numbered past the taken ones', () {
      expect(uniqueBaseName('Нова', taken), 'Нова');
      expect(
        uniqueBaseName('Демо: ТОВ «Приклад Трейд» (торгівля)', [
          ...taken,
          'Демо: ТОВ «Приклад Трейд» (торгівля) (2)',
        ]),
        'Демо: ТОВ «Приклад Трейд» (торгівля) (3)',
      );
    });

    test('the typed name wins; an empty one takes the suggestion', () {
      expect(
        checkBaseName(' Друга ', taken: taken, suggested: 'Демо'),
        'Друга',
      );
      expect(checkBaseName('  ', taken: taken, suggested: 'Демо'), 'Демо');
      String? refused(String typed, {String? suggested}) {
        try {
          checkBaseName(typed, taken: taken, suggested: suggested);
          return null;
        } on RpcException catch (e) {
          return ValidationErrors.of(e).fieldMessage('name');
        }
      }

      expect(refused(''), 'Вкажіть назву бази');
      expect(
        refused('моя тестова тов'),
        'База з назвою «моя тестова тов» уже є. Оберіть іншу назву',
      );
      expect(refused('я' * 101), 'Назва — не довше 100 символів');
      expect(refused('я' * 100), isNull);
    });
  });
}
