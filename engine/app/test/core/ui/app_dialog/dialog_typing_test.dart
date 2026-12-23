// Keys typed immediately after a click opens a dialog go into the dialog. Every
// dialog opens through the seam (`showAppDialog`,
// core/ui/app_dialog/app_dialog.dart), and the seam begins
// `TypedIntoField.dialog` for it: a form field in the dialog takes the keyboard
// with the first frame of the dialog or after it, and on the web with the
// semantics tree on, the browser's input becomes the field's later still.
// Without this, «abc12345» typed right after a click on «Скинути…» is lost or
// becomes «bc12345». A password of a dialog stays out of it.
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/form_dialog/form_dialog.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';

/// A computer (on Linux, a click outside a text field takes the keyboard out of
/// it immediately). [web] is a browser with the semantics tree on: no text
/// input of the page has the DOM focus yet, so the browser types nothing for a
/// key by itself. Otherwise it is the desktop client, which types every key
/// that the client leaves alone into the field with the keyboard.
void _platform({required bool web}) {
  refKeepsTypedKeys = web;
  addTearDown(() => refKeepsTypedKeys = kIsWeb);
  final hasFocus = browserTextFieldHasFocus;
  browserTextFieldHasFocus = () => !web;
  addTearDown(() => browserTextFieldHasFocus = hasFocus);
  debugDefaultTargetPlatformOverride = TargetPlatform.linux;
}

const _name = FieldMeta(name: 'name', label: 'Назва', kind: FieldKind.string);
const _password = FieldMeta(
  name: 'secret',
  label: 'Пароль',
  kind: FieldKind.string,
  masked: true,
);

/// What the dialogs of a test answered.
final class _Answers {
  final saved = <Map<String, Object?>>[];
  bool? confirmed;
}

/// Pumps a page with its own text field («Примітка», with the keyboard in it)
/// and the buttons that open a form of [field] and a question.
Future<_Answers> _pump(WidgetTester tester, {FieldMeta field = _name}) async {
  final answers = _Answers();
  await pumpHost(
    tester,
    Builder(
      builder: (context) => Column(
        children: [
          const TextField(key: Key('page-note'), autofocus: true),
          FilledButton(
            key: const Key('open-form'),
            onPressed: () => unawaited(
              showFormDialog<String>(
                context,
                id: 'probe',
                title: 'Форма',
                fields: [field],
                saveLabel: 'Продовжити',
                save: (values) async {
                  answers.saved.add(values);
                  return 'ok';
                },
              ),
            ),
            child: const Text('Відкрити форму'),
          ),
          FilledButton(
            key: const Key('open-question'),
            onPressed: () async => answers.confirmed = await showConfirmDialog(
              context,
              title: 'Питання',
              message: 'Продовжити?',
              confirmLabel: 'Так',
            ),
            child: const Text('Спитати'),
          ),
        ],
      ),
    ),
  );
  return answers;
}

/// Pumps a page whose «Примітка» field holds «Київ» with the caret before «їв»;
/// F4 there opens a question (a key that opens a dialog from a field).
Future<void> _pumpFieldWithText(WidgetTester tester) async {
  final note = TextEditingController(text: 'Київ')
    ..selection = const TextSelection.collapsed(offset: 2);
  addTearDown(note.dispose);
  await pumpHost(
    tester,
    Builder(
      builder: (context) => CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.f4): () => unawaited(
            showConfirmDialog(
              context,
              title: 'Питання',
              message: 'Продовжити?',
              confirmLabel: 'Так',
            ),
          ),
        },
        child: TextField(
          key: const Key('page-note'),
          controller: note,
          autofocus: true,
        ),
      ),
    ),
  );
}

/// Pumps a page whose button opens a form of «Ім'я» and «Посада» immediately.
Future<void> _pumpTwoFields(WidgetTester tester) => pumpHost(
  tester,
  Builder(
    builder: (context) => FilledButton(
      key: const Key('open-two'),
      onPressed: () => unawaited(
        showFormDialog<String>(
          context,
          id: 'two',
          title: 'Форма',
          fields: const [
            FieldMeta(name: 'name', label: 'Ім\'я', kind: FieldKind.string),
            FieldMeta(
              name: 'position',
              label: 'Посада',
              kind: FieldKind.string,
            ),
          ],
          saveLabel: 'Записати',
          save: (_) async => 'ok',
        ),
      ),
      child: const Text('Відкрити'),
    ),
  ),
);

void main() {
  // The keyboard came back from a dialog into the field with all of its text
  // selected, and the next key replaced it.
  testWidgets('a dialog opened by a key from a field and closed by Esc: the '
      'caret is back where it was, nothing selected', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    await _pumpFieldWithText(tester);
    final screen = ScreenHarness(tester);
    final note = screen.byKey(TextFieldHarness.kind, const Key('page-note'));
    expect(note.hasFocus, isTrue);
    await screen.keys.press(LogicalKeyboardKey.f4);
    expect(screen.first(ConfirmDialogHarness.kind), isShown);
    await screen.keys.escape();
    expect(screen.all(ConfirmDialogHarness.kind), isEmpty);
    expect(note.hasFocus, isTrue);
    await screen.keys.typeAtCaret('х');
    expect(note.text, 'Кихїв');
    debugDefaultTargetPlatformOverride = null;
  });

  for (final web in [true, false]) {
    final where = web ? 'the web' : 'the desktop';

    testWidgets('$where: a click opens a form, the text typed at once is in '
        'its field, nothing in the field of the page', (tester) async {
      _platform(web: web);
      await _pump(tester);
      final screen = ScreenHarness(tester);
      await screen
          .byKey(ButtonHarness.kind, const Key('open-form'))
          .tapWithoutSettle();
      await screen.keys.typeAsTheBrowserAtOnce('abc12345');
      final form = screen.first(FormDialogHarness.kind);
      expect(form.field('name').text, 'abc12345');
      expect(
        screen.byKey(TextFieldHarness.kind, const Key('page-note')).text,
        '',
      );
      debugDefaultTargetPlatformOverride = null;
    });

    // Only the login screen may buffer a password: a password of a dialog gets
    // nothing typed before it had the keyboard, and those keys go nowhere else
    // either, neither into the field of the page nor as a save.
    testWidgets('$where: a click opens a form of a password, the keys typed '
        'at once go nowhere — not into the password, not into the page', (
      tester,
    ) async {
      _platform(web: web);
      final answers = await _pump(tester, field: _password);
      final screen = ScreenHarness(tester);
      await screen
          .byKey(ButtonHarness.kind, const Key('open-form'))
          .tapWithoutSettle();
      await screen.keys.typeAsTheBrowserAtOnce('secret1⏎');
      final form = screen.first(FormDialogHarness.kind);
      expect(form, isShown);
      expect(form.field('secret').text, '');
      expect(answers.saved, isEmpty);
      expect(
        screen.byKey(TextFieldHarness.kind, const Key('page-note')).text,
        '',
      );
      debugDefaultTargetPlatformOverride = null;
    });

    testWidgets('$where: a click opens a question, Enter typed at once is '
        'the question\'s, the letters before it reach no field', (
      tester,
    ) async {
      _platform(web: web);
      final answers = await _pump(tester);
      final screen = ScreenHarness(tester);
      await screen
          .byKey(ButtonHarness.kind, const Key('open-question'))
          .tapWithoutSettle();
      await screen.keys.typeAsTheBrowserAtOnce('ab⏎');
      expect(screen.all(ConfirmDialogHarness.kind), isEmpty);
      expect(answers.confirmed, isNotNull);
      expect(
        screen.byKey(TextFieldHarness.kind, const Key('page-note')).text,
        '',
      );
      debugDefaultTargetPlatformOverride = null;
    });
  }

  // A menu closed with the keyboard back in the text field it was in
  // (`BackMenuAnchor` → `TypedWhileLoading.menuClosed`): what is typed in the
  // next frames is held for a dialog that the entry may open. If none opens, it
  // belongs to the field, Backspace too (the web takes that key only through
  // the browser's input, so the held one is given as typing, not as a bare
  // key).
  for (final web in [true, false]) {
    final where = web ? 'the web' : 'the desktop';
    testWidgets('$where: a menu closed, the keyboard back in «Київ|», '
        '«ab⌫c» at once: «Київac»', (tester) async {
      _platform(web: web);
      final note = TextEditingController(text: 'Київ')
        ..selection = const TextSelection.collapsed(offset: 4);
      addTearDown(note.dispose);
      await pumpHost(
        tester,
        CallbackShortcuts(
          bindings: {
            // What `BackMenuAnchor` does as its menu closes by Esc.
            const SingleActivator(LogicalKeyboardKey.f6): () =>
                TypedWhileLoading.menuClosed(
                  FocusManager.instance.primaryFocus,
                ),
          },
          child: TextField(
            key: const Key('page-note'),
            controller: note,
            autofocus: true,
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      final field = screen.byKey(TextFieldHarness.kind, const Key('page-note'));
      expect(field.hasFocus, isTrue);
      await screen.keys.pressBeforeFrame(LogicalKeyboardKey.f6);
      await screen.keys.typeAsTheBrowserAtOnce('ab');
      await screen.keys.send(LogicalKeyboardKey.backspace);
      await screen.keys.typeAsTheBrowserAtOnce('c');
      await screen.settle();
      expect(field.text, 'Київac');
      debugDefaultTargetPlatformOverride = null;
    });
  }

  // Tab while the field of the dialog has the keyboard but the browser's input
  // is not yet its own (a key every 5–10 ms in the driver) moves to the next
  // field, and «Іван» stays.
  testWidgets('the web: a click opens a form of two fields, a frame after '
      'each key of «Іван⇥Бух»: «Іван» in the first, «Бух» in the second', (
    tester,
  ) async {
    _platform(web: true);
    await _pumpTwoFields(tester);
    final screen = ScreenHarness(tester);
    await screen
        .byKey(ButtonHarness.kind, const Key('open-two'))
        .tapWithoutSettle();
    for (final ch in 'Іван\tБух'.characters) {
      if (ch == '\t') {
        await screen.keys.down(LogicalKeyboardKey.tab);
        await screen.keys.up(LogicalKeyboardKey.tab);
      } else {
        await screen.keys.typeAsTheBrowserAtOnce(ch);
      }
      await tester.pump(const Duration(milliseconds: 10));
    }
    await screen.settle();
    final form = screen.first(FormDialogHarness.kind);
    expect(
      [form.field('name').text, form.field('position').text],
      ['Іван', 'Бух'],
    );
    debugDefaultTargetPlatformOverride = null;
  });
}
