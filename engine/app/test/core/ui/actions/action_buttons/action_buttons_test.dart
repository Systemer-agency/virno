import 'dart:async';

// ActionButtons and the pipeline of an action: labels with keys, the look by
// the kind of the action, the reason an unavailable one gives, the question of
// a destructive one and the snack bars of the result.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/actions.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/error_view/error_view.dart';

import '../../../../harness_core/harness.dart';
import '../action_host/action_host_harness.dart';

import 'package:oblik/core/models/server_enums.g.dart';

void main() {
  testWidgets('buttons: labels, keys in the tooltips, looks, reasons, '
      'semantics', (tester) async {
    final screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'create',
        label: 'Створити',
        icon: DsIcons.add,
        primary: true,
        shortcut: AppCommands.create,
        run: () async => null,
      ),
      AppAction(id: 'history', label: 'Історія змін', run: () async => null),
      AppAction(
        id: 'markDeletion',
        label: 'Позначити на вилучення',
        destructive: true,
        confirm: 'Позначити документ на вилучення?',
        shortcut: AppCommands.markDeletion,
        run: () async => null,
      ),
      AppAction(
        id: 'post',
        label: 'Провести',
        enabled: false,
        disabledReason: 'Період закрито',
        run: () async => null,
      ),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    expect(buttons.labels, [
      'Створити',
      'Історія змін',
      'Позначити на вилучення',
      'Провести',
    ]);
    expect(buttons.reasonOf('create'), 'Створити (Ins)');
    expect(buttons.reasonOf('markDeletion'), 'Позначити на вилучення (Del)');
    expect(buttons.lookOf('create'), ButtonLook.filled);
    expect(buttons.lookOf('history'), ButtonLook.outlined);
    expect(buttons.isDanger('markDeletion'), isTrue);
    expect(buttons.isDanger('history'), isFalse);
    expect(buttons.canRun('create'), isTrue);
    expect(buttons.canRun('post'), isFalse);
    expect(buttons.reasonOf('post'), 'Період закрито');
    // An action that is available and has no key has no tooltip at all.
    expect(buttons.reasonOf('history'), isNull);
    expect(buttons.hasSemanticsId('post'), isTrue);
    expect(buttons.hasSemanticsId('nothing'), isFalse);
  });

  // The main action with its variants in the menu of one split button:
  // «Провести ▾», «Записати і закрити ▾».
  group('an action with a menu', () {
    List<AppAction> actions(List<String> log) {
      AppAction a(
        String id,
        String label, {
        List<String> menu = const [],
        bool primary = false,
        SingleActivator? key,
        String? buttonLabel,
      }) => AppAction(
        id: id,
        label: label,
        menu: menu,
        primary: primary,
        shortcut: key,
        buttonLabel: buttonLabel,
        run: () async {
          log.add(id);
          return null;
        },
      );
      return [
        a(
          'post',
          'Провести і закрити',
          primary: true,
          key: AppCommands.submit,
          buttonLabel: 'Провести',
          menu: const ['post', 'postStay', 'save'],
        ),
        a('postStay', 'Провести', key: AppCommands.submitAndStay),
        a('save', 'Записати', key: AppCommands.save),
        a('history', 'Історія змін'),
      ];
    }

    testWidgets('one filled split button; the actions of its menu are its '
        'entries, not buttons, and «⋮» has nothing of them to show', (
      tester,
    ) async {
      final log = <String>[];
      final screen = await pumpActionScreen(tester, actions(log));
      final buttons = screen.first(ActionButtonsHarness.kind);
      expect(buttons.labels, [
        'Провести',
        'Ще: Провести, Записати',
        'Історія змін',
      ]);
      final split = buttons.split('post');
      expect(split.look, ButtonLook.filled);
      // The key in the tooltip, with what the main part does.
      expect(split.tooltip, 'Провести і закрити (Ctrl+Enter)');
      expect(screen.first(ActionHostHarness.kind).withoutTarget, isEmpty);
      var menu = await buttons.openMenu('post');
      expect(menu.labels, [
        'Провести і закрити Ctrl+Enter',
        'Провести Ctrl+Shift+Enter',
        'Записати Ctrl+S',
      ]);
      await menu.choose(const Key('action-postStay'));
      expect(log, ['postStay']);
      menu = await buttons.openMenu('post');
      await menu.choose(const Key('action-post-entry'));
      await split.tap();
      expect(log, ['postStay', 'post', 'post']);
    });

    testWidgets('the keys of the entries work as before', (tester) async {
      final log = <String>[];
      final screen = await pumpActionScreen(tester, actions(log));
      await screen.keys.save();
      await screen.keys.submit();
      expect(log, ['save', 'post']);
    });

    testWidgets('the menu not drawn: its entries are buttons again', (
      tester,
    ) async {
      final screen = await pumpActionScreen(
        tester,
        actions([]),
        only: const ['save', 'history'],
      );
      expect(screen.first(ActionButtonsHarness.kind).labels, [
        'Записати',
        'Історія змін',
      ]);
    });
  });

  testWidgets('only shows the named actions in the order of the list', (
    tester,
  ) async {
    final screen = await pumpActionScreen(
      tester,
      [
        AppAction(id: 'a', label: 'А', run: () async => null),
        AppAction(id: 'b', label: 'Б', run: () async => null),
        AppAction(id: 'c', label: 'В', run: () async => null),
      ],
      only: const ['c', 'a'],
    );
    final host = screen.first(ActionHostHarness.kind);
    expect(host.ids, ['a', 'b', 'c']);
    expect(host.buttons.labels, ['А', 'В']);
  });

  testWidgets('a destructive action asks first', (tester) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'markDeletion',
        label: 'Позначити на вилучення',
        destructive: true,
        confirm: 'Позначити документ на вилучення?',
        run: () async {
          log.add('mark');
          return 'Позначено на вилучення';
        },
      ),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    await buttons.run('markDeletion');
    final question = screen.confirmDialog;
    expect(question.title, 'Позначити на вилучення?');
    expect(question.message, 'Позначити документ на вилучення?');
    expect(question.isDestructive, isTrue);
    expect(question.confirmButton.label, 'Позначити на вилучення');
    await question.cancel();
    expect(log, isEmpty);
    await buttons.run('markDeletion');
    await screen.confirmDialog.confirm();
    expect(log, ['mark']);
    expect(screen.snack.message, 'Позначено на вилучення');
  });

  testWidgets('a dialog the action opened stops the spinner of its button', (
    tester,
  ) async {
    late ScreenHarness screen;
    screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'create',
        label: 'Створити',
        run: () async {
          final saved = await showConfirmDialog(
            screen.first(ActionButtonsHarness.kind).element,
            title: 'Новий користувач',
            message: 'Записати?',
            confirmLabel: 'Записати',
          );
          return saved ? 'Записано' : null;
        },
      ),
      AppAction(id: 'open', label: 'Змінити', run: () async => null),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    await buttons.run('create');
    // The form is modal by itself: the button waits without a spinner, and
    // no other action starts meanwhile.
    expect(buttons.isBusy('create'), isFalse);
    expect(buttons.canRun('create'), isFalse);
    expect(buttons.canRun('open'), isFalse);
    await screen.confirmDialog.confirm();
    expect(screen.snack.message, 'Записано');
    expect(buttons.canRun('create'), isTrue);
    expect(buttons.canRun('open'), isTrue);
  });

  testWidgets('an available button tells what it does, a command of the model '
      'can be the main one', (tester) async {
    final screen = await pumpActionScreen(tester, [
      AppAction.fromCommand(
        CommandMeta.fromJson({
          'id': 'fill',
          'label': 'Заповнити',
          'hint': 'Додає всі товари з обліковим залишком',
        }),
        primary: true,
        run: () async => null,
      ),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    expect(buttons.canRun('fill'), isTrue);
    expect(buttons.reasonOf('fill'), 'Додає всі товари з обліковим залишком');
    expect(buttons.lookOf('fill'), ButtonLook.filled);
  });

  testWidgets('a tooltip says the key once: a hint that names it is the '
      'whole tooltip', (tester) async {
    const save = SingleActivator(LogicalKeyboardKey.keyS, control: true);
    final screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'save',
        label: 'Записати',
        shortcut: save,
        hint: 'Записати зміни документа (Ctrl+S)',
        run: () async => null,
      ),
      AppAction(
        id: 'fill',
        label: 'Заповнити',
        shortcut: const SingleActivator(LogicalKeyboardKey.f9, alt: true),
        hint: 'Додає всі товари з обліковим залишком',
        run: () async => null,
      ),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    expect(buttons.reasonOf('save'), 'Записати зміни документа (Ctrl+S)');
    expect(
      buttons.reasonOf('fill'),
      'Заповнити (Alt+F9). Додає всі товари з обліковим залишком',
    );
  });

  testWidgets('a button pressed from the keyboard has the focus again when '
      'its action ends', (tester) async {
    final done = Completer<String?>();
    final screen = await pumpActionScreen(tester, [
      AppAction(id: 'next', label: 'Далі', run: () => done.future),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    await buttons.action('next').focus();
    expect(buttons.action('next').hasFocus, isTrue);
    // The spinner of the busy button never settles.
    HarnessSettle.framesOnly();
    await screen.keys.enter();
    expect(buttons.isBusy('next'), isTrue);
    done.complete(null);
    await HarnessSettle.run(tester);
    expect(buttons.isBusy('next'), isFalse);
    expect(buttons.action('next').hasFocus, isTrue);
    // So the next Enter runs it again.
    expect(buttons.canRun('next'), isTrue);
  });

  testWidgets('when the action replaced its button, the main button of the '
      'place takes the focus', (tester) async {
    // «Далі» of the last step of a wizard becomes «Створити».
    var last = false;
    final log = <String>[];
    final screen = await pumpActionScreenOf(tester, (rebuild) {
      return [
        AppAction(id: 'back', label: 'Назад', run: () async => null),
        if (!last)
          AppAction(
            id: 'next',
            label: 'Далі',
            primary: true,
            run: () async {
              rebuild(() => last = true);
              return null;
            },
          )
        else
          AppAction(
            id: 'create',
            label: 'Створити',
            primary: true,
            run: () async {
              log.add('create');
              return null;
            },
          ),
      ];
    });
    final buttons = screen.first(ActionButtonsHarness.kind);
    await buttons.action('next').focus();
    await screen.keys.enter();
    expect(buttons.labels, ['Назад', 'Створити']);
    expect(buttons.action('create').hasFocus, isTrue);
    await screen.keys.enter();
    expect(log, ['create']);
  });

  testWidgets('the focus an action put elsewhere stays there', (tester) async {
    late ScreenHarness screen;
    screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'next',
        label: 'Далі',
        run: () async {
          // As a form does with its first wrong field.
          focusNodeInside(screen.textField('Коментар').element)?.requestFocus();
          return null;
        },
      ),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    await buttons.action('next').focus();
    await screen.keys.enter();
    expect(screen.textField('Коментар').hasFocus, isTrue);
    expect(buttons.action('next').hasFocus, isFalse);
  });

  testWidgets('a destructive action without a question asks in its own run', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'delete',
        label: 'Видалити…',
        destructive: true,
        run: () async {
          log.add('own question');
          return null;
        },
      ),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    expect(buttons.isDanger('delete'), isTrue);
    await buttons.run('delete');
    expect(log, ['own question']);
  });

  testWidgets('an action with a question asks without being destructive', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'fill',
        label: 'Заповнити',
        confirm: 'Табличну частину буде перезаповнено. Продовжити?',
        run: () async {
          log.add('fill');
          return null;
        },
      ),
    ]);
    await screen.first(ActionButtonsHarness.kind).run('fill');
    expect(screen.confirmDialog.isDestructive, isFalse);
    await screen.confirmDialog.confirm();
    expect(log, ['fill']);
    expect(screen.snackMessages, isEmpty);
  });

  testWidgets('an error goes to the error snack bar', (tester) async {
    final screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'post',
        label: 'Провести',
        shortcut: AppCommands.submit,
        run: () async => throw const UserError('Не заповнено контрагента'),
      ),
    ]);
    await screen.first(ActionButtonsHarness.kind).run('post');
    expect(screen.snack.message, 'Не заповнено контрагента');
    expect(screen.snack.backgroundColor, AppTheme.of().colorScheme.error);
    expect(screen.first(ActionHostHarness.kind).isBusy, isFalse);
  });

  testWidgets('an unavailable button does not run', (tester) async {
    final log = <String>[];
    final screen = await pumpActionScreen(tester, [
      AppAction(
        id: 'post',
        label: 'Провести',
        enabled: false,
        run: () async {
          log.add('post');
          return null;
        },
      ),
    ]);
    await screen.first(ActionButtonsHarness.kind).run('post');
    expect(log, isEmpty);
  });

  testWidgets('fromCommand takes the availability and the reason', (
    tester,
  ) async {
    const post = CommandMeta(
      id: 'post',
      label: 'Провести',
      method: 'doc.post',
      standard: StandardCommand.post,
    );
    const mark = CommandMeta(
      id: 'markDeletion',
      label: 'Позначити на вилучення',
      method: 'doc.markDeletion',
      destructive: true,
      confirm: 'Позначити документ на вилучення?',
      standard: StandardCommand.markDeletion,
    );
    const available = AvailableActions([
      AvailableAction(id: 'post', enabled: false, reason: 'Документ проведено'),
      AvailableAction(id: 'markDeletion'),
    ]);
    final screen = await pumpActionScreen(tester, [
      AppAction.fromCommand(
        post,
        available: available,
        shortcut: AppCommands.submit,
        run: () async => null,
      ),
      AppAction.fromCommand(mark, available: available, run: () async => null),
      AppAction.fromCommand(
        post.copyAs('unpost', 'Скасувати проведення'),
        run: () async => null,
      ),
    ]);
    final buttons = screen.first(ActionButtonsHarness.kind);
    expect(buttons.labels, [
      'Провести',
      'Позначити на вилучення',
      'Скасувати проведення',
    ]);
    expect(buttons.canRun('post'), isFalse);
    expect(buttons.reasonOf('post'), 'Документ проведено');
    expect(buttons.canRun('markDeletion'), isTrue);
    expect(buttons.isDanger('markDeletion'), isTrue);
    // Without `available` the action is available.
    expect(buttons.canRun('unpost'), isTrue);
  });
}

extension on CommandMeta {
  CommandMeta copyAs(String id, String label) =>
      CommandMeta(id: id, label: label, method: method);
}
