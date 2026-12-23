// Tests `showFormDialog` («Форми»): Ctrl+Enter saves, Enter in the last field
// moves to the main button, the required fields are checked before the save,
// Esc with and without changes, the messages of 1001 under the fields, any
// other error in the banner, and the busy main button.
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/form_dialog/form_dialog.dart';
import 'package:oblik/core/validation/form_validation.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import '../fields/field_editor/field_editor_harness.dart';

const _fields = [
  FieldMeta(
    name: 'name',
    label: 'Назва',
    kind: FieldKind.string,
    required: true,
  ),
  FieldMeta(name: 'note', label: 'Примітка', kind: FieldKind.string),
];

Future<DialogAnswer<String>> _open(
  WidgetTester tester,
  Future<String> Function(Map<String, Object?> values) save, {
  Map<String, Object?> initial = const {},
}) => openDialog<String>(
  tester,
  (c) => showFormDialog<String>(
    c,
    id: 'variant',
    title: 'Новий варіант',
    fields: _fields,
    initial: initial,
    save: save,
  ),
);

FormDialogHarness _dialog(WidgetTester tester) =>
    ScreenHarness(tester).first(FormDialogHarness.kind);

void main() {
  testWidgets('a finger reads «Записати» without the key', (tester) async {
    late BuildContext host;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [rpcProvider.overrideWithValue(FakeRpc())],
        child: MaterialApp(
          theme: AppTheme.of(),
          // The app's scope, which is above the dialogs too.
          builder: (context, child) => InputModeScope(child: child!),
          home: Scaffold(
            body: Builder(
              builder: (context) {
                host = context;
                return const SizedBox.expand();
              },
            ),
          ),
        ),
      ),
    );
    unawaited(
      showFormDialog<String>(
        host,
        id: 'variant',
        title: 'Новий варіант',
        fields: _fields,
        save: (v) async => 'ok',
      ),
    );
    await tester.pumpAndSettle();
    final dialog = _dialog(tester);
    expect(dialog.saveButton.label, 'Записати (Ctrl+Enter)');
    await dialog.field('name').touch();
    expect(dialog.saveButton.label, 'Записати');
  });

  testWidgets('Ctrl+Enter saves and closes with the result of the save', (
    tester,
  ) async {
    Map<String, Object?>? sent;
    final answer = await _open(tester, (v) async {
      sent = v;
      return 'ok';
    });
    final dialog = _dialog(tester);
    expect(dialog.title, 'Новий варіант');
    expect(dialog.id, 'variant');
    expect(dialog.saveButton.label, 'Записати (Ctrl+Enter)');
    expect(ScreenHarness(tester).focusedFieldName, 'name');

    await dialog.field('name').enterText('Квартал');
    await dialog.submit();
    expect(sent, {'name': 'Квартал'});
    expect(answer.value, 'ok');
  });

  testWidgets('Enter in the last field goes to the main button', (
    tester,
  ) async {
    await _open(tester, (v) async => 'ok');
    final dialog = _dialog(tester);
    // With two fields, Enter goes from field to field.
    expect(dialog.has(EnterSubmitsHarness.kind), isFalse);
    await dialog.field('name').commitText('Квартал');
    expect(ScreenHarness(tester).focusedFieldName, 'note');
    await dialog.field('note').commit();
    expect(dialog.saveButton.hasFocus, isTrue);
  });

  testWidgets(
    'the arrows move the caret in the fields of the dialog, ↑ ↓ between the lines of a field of several lines',
    (tester) async {
      await openDialog<String>(
        tester,
        (c) => showFormDialog<String>(
          c,
          id: 'variant',
          title: 'Новий варіант',
          fields: const [
            FieldMeta(name: 'name', label: 'Назва', kind: FieldKind.string),
            FieldMeta(name: 'note', label: 'Примітка', kind: FieldKind.text),
          ],
          save: (v) async => 'ok',
        ),
      );
      final dialog = _dialog(tester);
      final name = dialog.field('name');
      await name.enterText('Квартал');
      await dialog.keys.arrowLeft();
      expect(name.caret, 6);
      await dialog.keys.arrowRight();
      expect(name.caret, 7);
      expect(ScreenHarness(tester).focusedFieldName, 'name');

      final note = dialog.field('note');
      await note.focus();
      await note.enterText('Перший\nДругий рядок');
      await dialog.keys.arrowUp();
      expect(note.caret, 6);
      await dialog.keys.arrowLeft();
      expect(note.caret, 5);
      await dialog.keys.arrowDown();
      expect(note.caret, 12);
      expect(ScreenHarness(tester).focusedFieldName, 'note');
    },
  );

  testWidgets('a dialog of one field: Enter in it saves', (tester) async {
    final answer = await openDialog<String>(
      tester,
      (c) => showFormDialog<String>(
        c,
        id: 'variant',
        title: 'Новий варіант',
        fields: [_fields.first],
        save: (v) async => '${v['name']}',
      ),
    );
    final dialog = _dialog(tester);
    expect(dialog.has(EnterSubmitsHarness.kind), isTrue);
    await dialog.field('name').commitText('Квартал');
    expect(answer.value, 'Квартал');
  });

  testWidgets('a dialog without fields (a confirmation): the main button '
      'has the focus, Ctrl+Enter saves at once (w3-verify: «Затвердити '
      'фінансову звітність»)', (tester) async {
    final answer = await openDialog<String>(
      tester,
      (c) => showAppDialog<String>(
        c,
        builder: (_) => FormDialog<String>(
          id: 'approve',
          title: 'Затвердити',
          message: 'Буде збережено знімок форм.',
          fields: const [],
          save: (_) async => 'ok',
        ),
      ),
    );
    final dialog = _dialog(tester);
    expect(dialog.saveButton.hasFocus, isTrue);
    await ScreenHarness(tester).keys.submit();
    expect(answer.value, 'ok');
  });

  testWidgets('an empty required field is refused before the save, with '
      'the text of the server', (tester) async {
    var calls = 0;
    final answer = await _open(tester, (v) async {
      calls++;
      return 'ok';
    });
    final dialog = _dialog(tester);
    await dialog.field('note').enterText('Без назви');
    await dialog.saveButton.tap();
    expect(calls, 0);
    expect(answer.closed, isFalse);
    expect(dialog.field('name').errorText, 'Не заповнено поле «Назва»');
    expect(ScreenHarness(tester).focusedFieldName, 'name');

    await dialog.field('name').enterText('К');
    expect(dialog.field('name').errorText, isNull);
  });

  testWidgets('Esc without changes closes; with changes asks first', (
    tester,
  ) async {
    var answer = await _open(tester, (v) async => 'ok');
    await _dialog(tester).close();
    expect(answer.closed, isTrue);
    expect(answer.value, isNull);

    answer = await _open(tester, (v) async => 'ok');
    final dialog = _dialog(tester);
    await dialog.field('name').enterText('Квартал');
    await dialog.close();
    expect(answer.closed, isFalse);
    final question = dialog.unsavedQuestion;
    expect(question, isShown);
    await question.stay();
    expect(answer.closed, isFalse);
    expect(dialog.field('name').text, 'Квартал');

    await dialog.cancelButton.tap();
    await dialog.unsavedQuestion.discard();
    expect(answer.closed, isTrue);
    expect(answer.value, isNull);
  });

  testWidgets('1001: the messages under the fields, the focus on the first '
      'one; a message without a field in the banner', (tester) async {
    final answer = await _open(tester, (v) async {
      throw clientValidationError(const [
        FieldMessage(field: 'note', message: 'Примітка задовга'),
        FieldMessage(field: null, message: 'Варіант з такою назвою вже є'),
      ]);
    }, initial: {'name': 'Квартал'});
    final dialog = _dialog(tester);
    await dialog.submit();
    expect(answer.closed, isFalse);
    expect(dialog.field('note').errorText, 'Примітка задовга');
    expect(ScreenHarness(tester).focusedFieldName, 'note');
    expect(dialog.banner.details, ['Варіант з такою назвою вже є']);
  });

  testWidgets('any other error goes to the banner above the fields', (
    tester,
  ) async {
    final answer = await _open(
      tester,
      (v) async => throw const RpcException(
        code: 1005,
        message: 'Період закрито для змін',
      ),
      initial: {'name': 'Квартал'},
    );
    final dialog = _dialog(tester);
    await dialog.saveButton.tap();
    expect(answer.closed, isFalse);
    expect(dialog.banner.message, 'Період закрито для змін');
    await dialog.banner.close();
    expect(dialog.banner, isNotShown);
  });

  testWidgets('while saving the main button is busy; a second press does '
      'nothing', (tester) async {
    final done = Completer<String>();
    var calls = 0;
    final answer = await _open(tester, (v) {
      calls++;
      return done.future;
    }, initial: {'name': 'Квартал'});
    final dialog = _dialog(tester);
    HarnessSettle.framesOnly();
    await dialog.saveButton.tap();
    expect(dialog.saveButton.isEnabled, isFalse);
    await dialog.submit();
    expect(calls, 1);

    done.complete('ok');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(answer.value, 'ok');
  });
}
