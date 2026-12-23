// The first keys typed into a dialog that has just opened, with Tab typed at
// once, before the field of the dialog has the keyboard. `_Kind.typed` counts
// Tab as typing (typed_ahead.dart), nothing typed may be lost, and a form
// dialog moves on by Tab. The text before Tab must survive in two cases:
//
// * a command waits for the server first (`ActionHost.run` →
//   `TypedWhileLoading.openingWhile`, «Скинути…»): the door holds «ab⇥cd», the
//   dialog takes it (`_Door.takeHeld`), and `_IntoField._give` moves on at Tab,
//   so «ab» lands in the first field and «cd» in the second, not «abcd» in the
//   first;
// * the dialog opens at once (a click on «Створити» of «Користувачі»): Tab
//   comes before the field has the keyboard, `_IntoField._onKey` keeps it for
//   the dialog instead of ending the typing with
//   `_end(release: true, then: Tab)`, and `_end` must not drop what was kept
//   while the dialog is not built yet or its scope has the keyboard, so «ab» is
//   not lost (the driver types «Іван⇥Бухгалтер» at 0 and 10 ms, and «Ім'я» must
//   not stay empty).
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/form_dialog/form_dialog.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';

/// As in dialog_typing_test.dart: [web] is a browser with the semantics tree
/// on, where no text input of the page has the DOM focus yet; otherwise it is
/// the desktop.
void _platform({required bool web}) {
  refKeepsTypedKeys = web;
  addTearDown(() => refKeepsTypedKeys = kIsWeb);
  final hasFocus = browserTextFieldHasFocus;
  browserTextFieldHasFocus = () => !web;
  addTearDown(() => browserTextFieldHasFocus = hasFocus);
  debugDefaultTargetPlatformOverride = TargetPlatform.linux;
}

const _name = FieldMeta(name: 'name', label: 'Ім\'я', kind: FieldKind.string);
const _position = FieldMeta(
  name: 'position',
  label: 'Посада',
  kind: FieldKind.string,
);

/// Pumps a page with a button that opens a form of two fields: after [server]
/// completes (a command that asks the server first, held as `ActionHost` holds
/// it), or immediately if [server] is `null`.
Future<void> _pump(WidgetTester tester, {Completer<void>? server}) async {
  void open(BuildContext context) => unawaited(
    showFormDialog<String>(
      context,
      id: 'probe',
      title: 'Форма',
      fields: const [_name, _position],
      saveLabel: 'Записати',
      save: (_) async => 'ok',
    ),
  );
  await pumpHost(
    tester,
    Builder(
      builder: (context) => FilledButton(
        key: const Key('open-form'),
        onPressed: () {
          final wait = server;
          if (wait == null) {
            open(context);
            return;
          }
          // What `ActionHost.run` does for its command.
          TypedWhileLoading.openingWhile(wait.future);
          unawaited(
            wait.future.then((_) {
              if (context.mounted) open(context);
            }),
          );
        },
        child: const Text('Відкрити'),
      ),
    ),
  );
}

void main() {
  for (final web in [true, false]) {
    final where = web ? 'the web' : 'the desktop';

    testWidgets('$where: review — a command asks the server, then opens a '
        'form of two fields; «ab⇥cd» typed meanwhile: «ab» in the first, '
        '«cd» in the second (not «abcd» in the first)', (tester) async {
      _platform(web: web);
      final server = Completer<void>();
      await _pump(tester, server: server);
      final screen = ScreenHarness(tester);
      await screen
          .byKey(ButtonHarness.kind, const Key('open-form'))
          .tapWithoutSettle();
      await screen.keys.typeAsTheBrowserAtOnce('ab');
      await screen.keys.send(LogicalKeyboardKey.tab);
      await screen.keys.typeAsTheBrowserAtOnce('cd');
      server.complete();
      await screen.settle();
      final form = screen.first(FormDialogHarness.kind);
      expect(form, isShown);
      expect(
        [form.field('name').text, form.field('position').text],
        ['ab', 'cd'],
      );
      debugDefaultTargetPlatformOverride = null;
    });

    if (web) {
      testWidgets('$where: review — a click opens a form of two fields, '
          '«ab⇥cd» typed at once, before a frame: «ab» is not lost', (
        tester,
      ) async {
        _platform(web: web);
        await _pump(tester);
        final screen = ScreenHarness(tester);
        await screen
            .byKey(ButtonHarness.kind, const Key('open-form'))
            .tapWithoutSettle();
        // No frame between the keys (the driver's `typeRaw` at 0 ms).
        for (final (key, ch) in [
          (LogicalKeyboardKey.keyA, 'a'),
          (LogicalKeyboardKey.keyB, 'b'),
          (LogicalKeyboardKey.tab, null),
          (LogicalKeyboardKey.keyC, 'c'),
          (LogicalKeyboardKey.keyD, 'd'),
        ]) {
          await screen.keys.down(key, character: ch);
          await screen.keys.up(key);
        }
        await screen.settle();
        final form = screen.first(FormDialogHarness.kind);
        expect(form, isShown);
        expect(
          [form.field('name').text, form.field('position').text],
          ['ab', 'cd'],
        );
        debugDefaultTargetPlatformOverride = null;
      });
    }
  }
}
