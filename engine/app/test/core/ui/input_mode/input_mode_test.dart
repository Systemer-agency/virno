// The mode of input: a finger switches the app to the touch mode, a mouse back;
// the tooltips and menus of the actions carry their keys only for the mouse and
// the keyboard.
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/action_buttons/action_buttons.dart';
import 'package:oblik/core/ui/actions/action_host/action_host.dart';
import 'package:oblik/core/ui/actions/action_menu/action_menu.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/features/documents/document_extensions.dart';
import 'package:oblik/features/documents/document_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../ds/gallery_harness.dart';

/// A made-up module for the test: an action with its own key on the form of
/// every document type (the `documentForm` slot).
final _module = ClientModule(
  'test_touch',
  label: 'Тест',
  contributes: [
    documentForm.add(
      DocumentExtension(
        actions: (_) => [
          AppAction(
            id: 'test-touch',
            label: 'Дія модуля',
            shortcut: const SingleActivator(
              LogicalKeyboardKey.keyE,
              control: true,
              shift: true,
            ),
            run: () async => null,
          ),
        ],
      ),
    ),
  ],
);

final _actions = [
  AppAction(
    id: 'create',
    label: 'Створити',
    primary: true,
    shortcut: AppCommands.create,
    run: () async => null,
  ),
  AppAction(id: 'history', label: 'Історія змін', run: () async => null),
  AppAction(
    id: 'post',
    label: 'Провести',
    shortcut: AppCommands.submit,
    run: () async => null,
  ),
];

/// The app's server with an empty general document journal (no module type is
/// needed, since the mode belongs to the app, not to a type).
FakeRpc _rpc() =>
    standardRpc()
      ..on('doc.list', (p) => {'items': const <Object?>[], 'total': 0});

/// A screen of actions under its own [InputModeScope] (without the app).
Future<ScreenHarness> _pumpScope(WidgetTester tester) => pumpComponent(
  tester,
  InputModeScope(
    child: SizedBox(
      width: 800,
      height: 300,
      child: ActionHost(
        actions: _actions,
        child: Column(
          children: [
            const ActionButtons(),
            Builder(
              builder: (context) => Text(
                AppCommands.withKey(context, 'Оновити', AppCommands.refresh),
                key: const Key('refresh-tip'),
              ),
            ),
          ],
        ),
      ),
    ),
  ),
);

/// How many times each action of [_counted] ran.
final _runs = <String, int>{};

AppAction _counting(String id, String label, {SingleActivator? key}) =>
    AppAction(
      id: id,
      label: label,
      shortcut: key,
      run: () async {
        _runs[id] = (_runs[id] ?? 0) + 1;
        return null;
      },
    );

/// The actions of [_pumpShifting]: «Створити» and «Провести» have keys, which
/// only their tooltips name, so a change of the mode moves no button.
final _counted = [
  _counting('create', 'Створити', key: AppCommands.create),
  _counting('post', 'Провести', key: AppCommands.submit),
  _counting('history', 'Історія змін'),
  _counting('copy', 'Скопіювати', key: AppCommands.copy),
];

/// A row of buttons with keys, followed by «⋮»
/// (the «Скопіювати» action has no button), under the scope that the app has
/// above its pages and menus.
Future<ScreenHarness> _pumpShifting(WidgetTester tester) {
  _runs.clear();
  return pumpComponent(
    tester,
    SizedBox(
      width: 1000,
      height: 400,
      child: ActionHost(
        actions: _counted,
        child: const Align(
          alignment: Alignment.topLeft,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              ActionButtons(only: ['create', 'post', 'history']),
              ActionMoreButton(),
            ],
          ),
        ),
      ),
    ),
    builder: (context, child) => InputModeScope(child: child!),
  );
}

void main() {
  test('a press tells the mode by its device', () {
    expect(InputMode.ofPointer(PointerDeviceKind.touch), InputMode.touch);
    expect(InputMode.ofPointer(PointerDeviceKind.stylus), InputMode.touch);
    expect(
      InputMode.ofPointer(PointerDeviceKind.invertedStylus),
      InputMode.touch,
    );
    expect(InputMode.ofPointer(PointerDeviceKind.mouse), InputMode.pointer);
    expect(InputMode.ofPointer(PointerDeviceKind.trackpad), InputMode.pointer);
    expect(InputMode.ofPointer(PointerDeviceKind.unknown), isNull);
  });

  test('a build of its own starts with the pointer on the desktop', () {
    // The widget tests run on the desktop of the developer or the CI
    // (Linux, macOS, Windows), not on a phone: `defaultTargetPlatform`
    // (Android here) is the look of the widgets, not the device.
    expect(InputMode.initial, InputMode.pointer);
  });

  testWidgets('the app starts in the mode of the pointer, with the keys', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    final mode = app.harness(InputModeScopeHarness.kind);
    expect(mode.mode, InputMode.pointer);
    expect(app.journal.createButton.label, 'Створити');
    expect(app.journal.createButton.tooltip, 'Створити (Ins)');
  });

  testWidgets('a finger switches the app to the touch mode and drops the '
      'keys from the tooltips; the mouse brings them back', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents',
      window: WindowSize.phone,
    );
    final mode = app.harness(InputModeScopeHarness.kind);
    final title = app.screen.first(PageFrameHarness.kind);

    await title.touch();
    expect(mode.mode, InputMode.touch);
    expect(app.journal.createButton.label, 'Створити');
    expect(app.journal.createButton.tooltip, isNull);

    await title.click();
    expect(mode.mode, InputMode.pointer);
    expect(app.journal.createButton.label, 'Створити');
    expect(app.journal.createButton.tooltip, 'Створити (Ins)');
  });

  testWidgets('keys: in the tooltips for the mouse, none for a finger', (
    tester,
  ) async {
    final screen = await _pumpScope(tester);
    final mode = screen.first(InputModeScopeHarness.kind);
    final buttons = screen.first(ActionButtonsHarness.kind);
    final tip = screen.byKey(WidgetHarness.kind, const Key('refresh-tip'));
    expect(mode.mode, InputMode.pointer);
    expect(buttons.labels, ['Створити', 'Історія змін', 'Провести']);
    expect(buttons.reasonOf('create'), 'Створити (Ins)');
    expect(buttons.reasonOf('post'), 'Провести (Ctrl+Enter)');
    expect(tip.value, 'Оновити (Ctrl+Shift+F5)');

    await buttons.action('history').touch();
    expect(mode.mode, InputMode.touch);
    expect(buttons.labels, ['Створити', 'Історія змін', 'Провести']);
    expect(buttons.reasonOf('create'), isNull);
    expect(buttons.reasonOf('post'), isNull);
    expect(tip.value, 'Оновити');

    await buttons.action('history').click();
    expect(mode.mode, InputMode.pointer);
    expect(buttons.reasonOf('create'), 'Створити (Ins)');
    expect(buttons.reasonOf('post'), 'Провести (Ctrl+Enter)');
    expect(tip.value, 'Оновити (Ctrl+Shift+F5)');
  });

  testWidgets('a long press of a finger is the touch mode too', (tester) async {
    final screen = await _pumpScope(tester);
    final mode = screen.first(InputModeScopeHarness.kind);
    await screen.first(ActionButtonsHarness.kind).touchAndHold();
    expect(mode.mode, InputMode.touch);
  });

  testWidgets('a mouse that only moves, a tap of the tester and a key '
      'keep the mode', (tester) async {
    final screen = await _pumpScope(tester);
    final mode = screen.first(InputModeScopeHarness.kind);
    final buttons = screen.first(ActionButtonsHarness.kind);
    await buttons.action('history').touch();
    expect(mode.mode, InputMode.touch);

    // Moving the mouse over the buttons is not a press, so touch mode stays.
    await buttons.action('create').hover();
    await buttons.action('post').hover();
    expect(mode.mode, InputMode.touch);

    // Neither a test tap nor a key is a person's finger (HarnessFinger).
    await buttons.action('history').tap();
    await buttons.action('history').doubleTap();
    expect(mode.mode, InputMode.touch);

    await screen.keys.tab();
    expect(mode.mode, InputMode.touch);
    expect(buttons.reasonOf('create'), isNull);
  });

  testWidgets('the taps of a desktop test keep the mode of the pointer', (
    tester,
  ) async {
    final screen = await _pumpScope(tester);
    final mode = screen.first(InputModeScopeHarness.kind);
    final buttons = screen.first(ActionButtonsHarness.kind);
    await buttons.action('history').tap();
    await buttons.action('history').longPress();
    await buttons.action('history').rightClick();
    expect(mode.mode, InputMode.pointer);
    expect(buttons.reasonOf('create'), 'Створити (Ins)');
  });

  testWidgets('without a scope a widget reads the pointer', (tester) async {
    final screen = await pumpComponent(
      tester,
      Builder(
        builder: (context) => Text(
          AppCommands.withKey(context, 'Записати', AppCommands.save),
          key: const Key('label'),
        ),
      ),
    );
    expect(
      screen.byKey(WidgetHarness.kind, const Key('label')).value,
      'Записати (Ctrl+S)',
    );
  });

  testWidgets('an action a module adds to a slot loses its key in the touch '
      'mode as the built-in ones do', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc()..onValue('doc.get', invoiceJson()),
      location: '/documents/$invoiceId',
      modules: [_module],
    );
    final form = app.documentForm;
    expect(form.toolbarLabels, contains('Дія модуля'));
    expect(form.command('test-touch').tooltip, 'Дія модуля (Ctrl+Shift+E)');
    // «Провести ▾» says in its tooltip what its main part does, with the key.
    expect(form.mainButton.label, 'Провести');
    expect(form.mainButton.tooltip, 'Провести і закрити (Ctrl+Enter)');

    await app.screen.first(PageFrameHarness.kind).touch();
    expect(form.toolbarLabels, contains('Дія модуля'));
    expect(form.command('test-touch').tooltip, isNull);
    expect(form.toolbarLabels, contains('Провести'));
    expect(form.mainButton.tooltip, 'Провести і закрити');
    // The entries of its menu show no key to a finger either.
    final menu = await form.openMainMenu();
    expect(menu.labels, ['Провести і закрити', 'Провести', 'Записати']);
    expect(form.toolbarLabels.where((l) => l.contains('Ctrl')), isEmpty);
  });

  group('the first touch after the mouse (Т13а п. 1): the labels lose '
      'their keys, and the target under the finger does not move', () {
    testWidgets('in a browser with the semantics on the app gets the press '
        'after the page: the button under the finger runs', (tester) async {
      final page = InputModePage.install();
      final screen = await _pumpShifting(tester);
      final mode = screen.first(InputModeScopeHarness.kind);
      final buttons = screen.first(ActionButtonsHarness.kind);
      await buttons.action('create').click();
      expect(_runs, {'create': 1});
      expect(mode.mode, InputMode.pointer);
      expect(buttons.labelOf('history'), 'Історія змін');

      await page.touch(buttons.action('history'));
      expect(_runs, {'create': 1, 'history': 1});
      expect(mode.mode, InputMode.touch);
      expect(buttons.labels, ['Створити', 'Провести', 'Історія змін']);
      expect(buttons.reasonOf('create'), isNull);

      // And back: the first click after a finger runs what it lands on.
      await buttons.action('history').click();
      expect(_runs, {'create': 1, 'history': 2});
      expect(buttons.labels, ['Створити', 'Провести', 'Історія змін']);
      expect(buttons.reasonOf('create'), 'Створити (Ins)');
    });

    testWidgets('«⋮» after the buttons opens at the first touch', (
      tester,
    ) async {
      final page = InputModePage.install();
      final screen = await _pumpShifting(tester);
      final more = screen.moreActions;
      await screen.first(ActionButtonsHarness.kind).action('create').click();
      expect(screen.has(ActionMenuHarness.kind), isFalse);

      await page.touch(more);
      expect(screen.has(ActionMenuHarness.kind), isTrue);
      expect(screen.actionMenu.ids, ['copy']);
      expect(screen.actionMenu.labelOf('copy'), 'Скопіювати');
    });

    testWidgets('a finger that rests on a button while the frames run: the '
        'button runs, its label loses the key at the lift', (tester) async {
      final screen = await _pumpShifting(tester);
      final mode = screen.first(InputModeScopeHarness.kind);
      final buttons = screen.first(ActionButtonsHarness.kind);
      await buttons.action('create').click();

      await touchResting(buttons.action('history'));
      expect(_runs, {'create': 1, 'history': 1});
      expect(mode.mode, InputMode.touch);
      expect(buttons.labelOf('post'), 'Провести');
    });

    testWidgets('a finger that rests past the hand-over: the labels change '
        'under it, the button it rests on still runs', (tester) async {
      final screen = await _pumpShifting(tester);
      final buttons = screen.first(ActionButtonsHarness.kind);
      await buttons.action('create').click();
      await touchResting(
        buttons.action('history'),
        rests: InputModeScope.handOver * 2,
      );
      expect(_runs, {'create': 1, 'history': 1});
      expect(buttons.labelOf('create'), 'Створити');
    });

    testWidgets('a finger the app never gets as a press (the action of a '
        'node) switches the labels soon after', (tester) async {
      final page = InputModePage.install();
      final screen = await _pumpShifting(tester);
      final buttons = screen.first(ActionButtonsHarness.kind);
      await buttons.action('create').click();
      await page.touchOnlyThePage(tester);
      expect(screen.first(InputModeScopeHarness.kind).mode, InputMode.touch);
      expect(buttons.labelOf('create'), 'Створити');
    });
  });
}
