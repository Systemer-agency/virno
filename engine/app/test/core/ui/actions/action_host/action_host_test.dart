// ActionHost: the keys of the actions of a screen and its busy state.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/action_host/action_host.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';

import '../../../../harness_core/harness.dart';
import 'action_host_harness.dart';

/// An action that records its runs in [log].
AppAction logged(
  List<String> log,
  String id, {
  SingleActivator? shortcut,
  bool enabled = true,
  String? message,
}) => AppAction(
  id: id,
  label: id,
  shortcut: shortcut,
  enabled: enabled,
  run: () async {
    log.add(id);
    return message;
  },
);

void main() {
  testWidgets('a key runs its action and the text goes to a snack bar', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      logged(log, 'create', shortcut: AppCommands.create, message: 'Створено'),
      logged(log, 'save', shortcut: AppCommands.save),
    ]);
    await screen.keys.insertRow();
    expect(log, ['create']);
    expect(screen.snack.message, 'Створено');
    await screen.ctrl(LogicalKeyboardKey.keyS);
    expect(log, ['create', 'save']);
  });

  // On a Mac the combination is Command+C, not Ctrl+C. The keys of the
  // program take ⌘ on a Mac.
  testWidgets('on a Mac ⌘S and ⌘↵ run their actions, Ctrl+S does not', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      logged(log, 'save', shortcut: AppCommands.save),
      logged(log, 'submit', shortcut: AppCommands.submit),
    ]);
    await screen.ctrl(LogicalKeyboardKey.keyS);
    expect(log, isEmpty);
    await screen.keys.chord([
      LogicalKeyboardKey.metaLeft,
    ], LogicalKeyboardKey.keyS);
    expect(log, ['save']);
    await screen.keys.chord([
      LogicalKeyboardKey.metaLeft,
    ], LogicalKeyboardKey.enter);
    expect(log, ['save', 'submit']);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('on Linux Ctrl+S runs, ⌘S (the Super key) does not', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      logged(log, 'save', shortcut: AppCommands.save),
    ]);
    await screen.keys.chord([
      LogicalKeyboardKey.metaLeft,
    ], LogicalKeyboardKey.keyS);
    expect(log, isEmpty);
    await screen.ctrl(LogicalKeyboardKey.keyS);
    expect(log, ['save']);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  testWidgets('the keys of a list reach the host from the DenseTable', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      logged(log, 'create', shortcut: AppCommands.create),
      logged(log, 'copy', shortcut: AppCommands.copy),
      logged(log, 'open', shortcut: AppCommands.open),
      logged(log, 'markDeletion', shortcut: AppCommands.markDeletion),
    ]);
    final table = screen.first(DenseTableHarness.kind);
    await table.focus();
    expect(table.hasFocus, isTrue);
    await table.insert();
    await table.copySelected();
    await table.keys.edit();
    await table.deleteSelected();
    expect(log, ['create', 'copy', 'open', 'markDeletion']);
  });

  // A button in focus takes its own Enter (otherwise, on the database list of
  // the login screen, Tab reaches «Скинути…» and Enter logs in, as the Enter of
  // «Увійти» does); from the list, Enter runs the action of the screen.
  testWidgets('Enter on a button in the focus presses it; from the list it '
      'runs the Enter action of the screen', (tester) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      logged(
        log,
        'choose',
        shortcut: const SingleActivator(LogicalKeyboardKey.enter),
      ),
      logged(log, 'reset'),
    ]);
    await screen.keys.enter();
    expect(log, ['choose']);
    await screen.button(const Key('action-reset')).focus();
    await screen.keys.enter();
    expect(log, ['choose', 'reset']);
  });

  // A text field does not take Ins: the key of «Створити» acts from it, for
  // example from the date field of the ЕРПН simulator over the registry of tax
  // invoices. F2 and F9 run the actions of the screen too. Del stays with the
  // field and deletes a character.
  testWidgets('Ins and the F-keys in a text field run their actions; Del '
      'stays the field\'s own, Ctrl+S runs (the key named on a '
      'button acts from any focus of its host)', (tester) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      logged(log, 'create', shortcut: AppCommands.create),
      logged(log, 'markDeletion', shortcut: AppCommands.markDeletion),
      logged(log, 'open', shortcut: AppCommands.open),
      logged(log, 'save', shortcut: AppCommands.save),
      logged(log, 'submit', shortcut: AppCommands.submit),
    ]);
    final field = screen.textField('Коментар');
    await field.focus();
    await field.enterText('Оплата');
    await screen.keys.deleteRow();
    expect(log, isEmpty);
    expect(field.hasFocus, isTrue);
    expect(field.text, 'Оплата', reason: 'Del is the field\'s own');
    await screen.keys.edit();
    expect(log, ['open']);
    await screen.keys.insertRow();
    expect(log, ['open', 'create']);
    await screen.ctrl(LogicalKeyboardKey.keyS);
    await screen.ctrl(LogicalKeyboardKey.enter);
    expect(log, ['open', 'create', 'save', 'submit']);
    // The counterpart of Ins (a Mac has no Ins) works from the field too.
    await field.focus();
    await screen.keys.insertRowByPair();
    expect(log.last, 'create');
    expect(field.text, 'Оплата');
  });

  test('AppCommands.conflicts names a key two actions of one host share', () {
    Future<String?> run() async => null;
    final found = AppCommands.conflicts([
      AppAction(id: 'a', label: 'A', run: run, shortcut: AppCommands.submit),
      AppAction(id: 'b', label: 'B', run: run, shortcut: AppCommands.save),
      AppAction(id: 'c', label: 'C', run: run, shortcut: AppCommands.submit),
      AppAction(id: 'd', label: 'D', run: run),
    ]);
    expect(found, hasLength(1));
    expect(found.single, endsWith(': a, c'));
    expect(
      AppCommands.conflicts([
        AppAction(id: 'a', label: 'A', run: run, shortcut: AppCommands.save),
        AppAction(id: 'b', label: 'B', run: run, shortcut: AppCommands.print),
      ]),
      isEmpty,
    );
  });

  testWidgets('a debug build stops on a host whose two actions share a key', (
    tester,
  ) async {
    Future<String?> run() async => null;
    await tester.pumpWidget(
      MaterialApp(
        home: ActionHost(
          actions: [
            AppAction(
              id: 'post',
              label: 'Провести',
              run: run,
              shortcut: AppCommands.submit,
            ),
            AppAction(
              id: 'close',
              label: 'Закрити',
              run: run,
              shortcut: AppCommands.submit,
            ),
          ],
          child: const SizedBox(),
        ),
      ),
    );
    final error = tester.takeException();
    expect(error, isA<FlutterError>());
    expect('$error', contains('post, close'));
  });

  testWidgets('the key of an unavailable action does nothing and passes on', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(
      tester,
      [logged(log, 'create', shortcut: AppCommands.create, enabled: false)],
      outer: [logged(log, 'outer', shortcut: AppCommands.create)],
    );
    await screen.keys.insertRow();
    expect(log, ['outer']);
  });

  testWidgets('the key of an unavailable action with a reason says why', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(
      tester,
      [
        AppAction(
          id: 'post',
          label: 'Провести',
          shortcut: AppCommands.submit,
          enabled: false,
          disabledReason: 'Період закрито',
          run: () async {
            log.add('post');
            return null;
          },
        ),
      ],
      outer: [logged(log, 'outer', shortcut: AppCommands.submit)],
    );
    await screen.keys.submit();
    expect(log, isEmpty);
    expect(screen.snack.message, 'Період закрито');
  });

  // Otherwise Alt+F («Заповнити») pressed right after Enter in «За місяць» of a
  // payment does nothing: by the server's answer for the state before the edit,
  // the command is still unavailable.
  testWidgets('the key of an action unavailable now waits for the refresh '
      'of the state that is on its way, then runs the action', (tester) async {
    final log = <String>[];
    var filled = false;
    Completer<void>? refresh;
    late void Function(VoidCallback change) rebuild;
    final screen = await pumpActionScreenOf(tester, (setState) {
      rebuild = setState;
      return [
        AppAction(
          id: 'fill',
          label: 'Заповнити',
          shortcut: const SingleActivator(LogicalKeyboardKey.keyF, alt: true),
          enabled: filled,
          disabledReason: 'Заповніть поля: За місяць',
          run: () async {
            log.add('fill');
            return null;
          },
        ),
      ];
    }, pending: () => refresh?.future);
    // The month is typed: the answer of the server is on its way.
    await screen.first(TextFieldHarness.kind).focus();
    refresh = Completer<void>();
    await screen.keys.firstCommand();
    expect(log, isEmpty);
    expect(screen.snackMessages, isEmpty);

    // The answer arrives: the command can run now.
    rebuild(() => filled = true);
    refresh.complete();
    refresh = null;
    await screen.settle();
    expect(log, ['fill']);
    expect(screen.snackMessages, isEmpty);
  });

  testWidgets('the key that waited for the refresh says why the action '
      'still cannot run', (tester) async {
    final log = <String>[];
    Completer<void>? refresh;
    final screen = await pumpActionScreenOf(
      tester,
      (_) => [
        AppAction(
          id: 'fill',
          label: 'Заповнити',
          shortcut: const SingleActivator(LogicalKeyboardKey.keyF, alt: true),
          enabled: false,
          disabledReason: 'Заповніть поля: За місяць',
          run: () async {
            log.add('fill');
            return null;
          },
        ),
      ],
      pending: () => refresh?.future,
    );
    await screen.first(TextFieldHarness.kind).focus();
    refresh = Completer<void>();
    await screen.keys.firstCommand();
    expect(screen.snackMessages, isEmpty);
    refresh.complete();
    refresh = null;
    await screen.settle();
    expect(log, isEmpty);
    expect(screen.snack.message, 'Заповніть поля: За місяць');
  });

  testWidgets('while one action runs, no other starts', (tester) async {
    final log = <String>[];
    final done = Completer<String?>();
    final screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'post',
        label: 'Провести',
        shortcut: AppCommands.submit,
        run: () {
          log.add('post');
          return done.future;
        },
      ),
      logged(log, 'save', shortcut: AppCommands.save),
    ]);
    final host = screen.first(ActionHostHarness.kind);
    // The spinner of the busy button never settles.
    HarnessSettle.framesOnly();
    await screen.ctrl(LogicalKeyboardKey.enter);
    expect(host.isBusy, isTrue);
    expect(host.busyId, 'post');
    expect(host.buttons.isBusy('post'), isTrue);
    expect(host.buttons.canRun('save'), isFalse);
    await screen.ctrl(LogicalKeyboardKey.keyS);
    await screen.ctrl(LogicalKeyboardKey.enter);
    await host.runById('save');
    expect(log, ['post']);
    done.complete('Проведено');
    await host.settle();
    expect(host.isBusy, isFalse);
    expect(screen.snack.message, 'Проведено');
    await screen.ctrl(LogicalKeyboardKey.keyS);
    expect(log, ['post', 'save']);
  });

  testWidgets('run(id) starts an action by its id (a double click)', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      logged(log, 'open', shortcut: AppCommands.open),
      logged(log, 'locked', enabled: false),
    ]);
    final host = screen.first(ActionHostHarness.kind);
    expect(host.ids, ['open', 'locked']);
    await host.runById('open');
    await host.runById('locked');
    await host.runById('missing');
    await host.settle();
    expect(log, ['open']);
  });
}
