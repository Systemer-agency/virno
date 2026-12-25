// One action menu: in a phone window, the title bar of a page keeps its main
// buttons and leaves the rest to the single «⋮» of the screen: the screen's own
// `ActionMoreButton()`, which also holds the actions no button draws, or,
// without it, the one the first folding `ActionButtons` adds. The page frame
// has no separate menu. A tablet and the desktop keep every button; a place
// outside a title bar (a card, a dialog) keeps them on a phone too. The
// screen's own entries (`ActionMenuEntry`) go into the same «⋮» with one call.
// No type of the program appears here: the actions are made up, and
// `test_mod.fill` stands for an action a module adds.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/action_buttons/action_buttons.dart';
import 'package:oblik/core/ui/actions/action_host/action_host.dart';
import 'package:oblik/core/ui/actions/action_menu/action_menu.dart';
import 'package:oblik/core/ui/actions/action_target/action_target.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/ui/page_frame/page_frame.dart';

import '../../../../harness_core/harness.dart';

AppAction _action(
  List<String> log,
  String id,
  String label, {
  SingleActivator? key,
  bool primary = false,
}) => AppAction(
  id: id,
  label: label,
  shortcut: key,
  primary: primary,
  run: () async {
    log.add(id);
    return null;
  },
);

/// A journal of a made-up kind: «Провести» and «Скасувати проведення» on their
/// own buttons, «Оновити» on the screen's own icon, the module's «Заповнити»
/// and the main «Створити» on the last buttons, «Відкрити» and «Скопіювати» on
/// no button. With [ownMenu], the screen puts its «⋮» itself, after the
/// buttons; [extra] are its own entries.
Widget _journal(
  List<String> log, {
  bool ownMenu = true,
  List<ActionMenuEntry> extra = const [],
}) => ActionHost(
  actions: [
    _action(log, 'post', 'Провести', key: AppCommands.submit),
    _action(log, 'unpost', 'Скасувати проведення'),
    _action(log, 'refresh', 'Оновити', key: AppCommands.refresh),
    _action(log, 'test_mod.fill', 'Заповнити'),
    _action(log, 'create', 'Створити', key: AppCommands.create, primary: true),
    _action(log, 'open', 'Відкрити', key: AppCommands.open),
    _action(log, 'copy', 'Скопіювати', key: AppCommands.copy),
  ],
  child: PageFrame(
    title: 'Журнал документів',
    actions: [
      const ActionButtons(only: ['post', 'unpost']),
      ActionTarget(
        ids: const {'refresh'},
        child: IconButton(
          tooltip: 'Оновити',
          onPressed: () => log.add('refresh'),
          icon: const Icon(DsIcons.refresh),
        ),
      ),
      const ActionButtons(only: ['test_mod.fill', 'create']),
      if (ownMenu) ActionMoreButton(extra: extra),
    ],
    child: const SizedBox.expand(),
  ),
);

Future<ScreenHarness> _pump(
  WidgetTester tester,
  Widget child, {
  Size size = const Size(1280, 700),
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      // Above the navigator, as in the program: an open menu reads it too.
      builder: (context, child) => InputModeScope(child: child!),
      home: Scaffold(body: child),
    ),
  );
  await HarnessSettle.run(tester);
  return ScreenHarness(tester);
}

void main() {
  testWidgets('a phone: one «⋮» of the screen holds the folded buttons and '
      'the actions without a button; no second menu', (tester) async {
    final log = <String>[];
    final screen = await _pump(tester, _journal(log), size: WindowSize.phone);
    final bar = screen.first(ActionFoldHarness.kind);
    expect(bar.menus, 1);
    expect(bar.actionIds, ['create']);
    final frame = screen.first(PageFrameHarness.kind);
    expect(frame.actionLines, 1);
    expect(frame.actionLabels, ['Оновити', 'Створити (Ins)', 'Інші дії']);
    expect(screen.first(ActionHostHarness.kind).keyedWithoutTarget, isEmpty);

    await frame.openMoreActions();
    final menu = frame.actionMenu;
    // In the order of the host: the folded ones and those of no button.
    expect(menu.ids, ['post', 'unpost', 'test_mod.fill', 'open', 'copy']);
    expect(menu.labelOf('post'), 'Провести (Ctrl+Enter)');
    await menu.choose('test_mod.fill');
    expect(log, ['test_mod.fill']);
  });

  testWidgets('a phone held landscape folds the same way', (tester) async {
    final screen = await _pump(
      tester,
      _journal([]),
      size: WindowSize.phoneLandscape,
    );
    final bar = screen.first(ActionFoldHarness.kind);
    expect(bar.actionIds, ['create']);
    expect(bar.menus, 1);
  });

  testWidgets('a tablet and the desktop 1280×700: every button as it was, '
      '«⋮» holds only the actions without a button', (tester) async {
    for (final size in [
      const Size(1280, 700),
      WindowSize.tablet,
      WindowSize.tabletLandscape,
    ]) {
      final screen = await _pump(tester, _journal([]), size: size);
      final bar = screen.first(ActionFoldHarness.kind);
      expect(bar.actionIds, [
        'post',
        'unpost',
        'test_mod.fill',
        'create',
      ], reason: '$size');
      final frame = screen.first(PageFrameHarness.kind);
      expect(frame.actionLabels, [
        'Провести (Ctrl+Enter)',
        'Скасувати проведення',
        'Оновити',
        'Заповнити',
        'Створити (Ins)',
        'Інші дії',
      ], reason: '$size');
      await frame.openMoreActions();
      expect(frame.actionMenu.ids, ['open', 'copy'], reason: '$size');
      await frame.actionMenu.keys.escape();
    }
  });

  testWidgets('without a «⋮» of the screen the first folding buttons add '
      'one, for the folded actions only', (tester) async {
    final log = <String>[];
    final screen = await _pump(
      tester,
      _journal(log, ownMenu: false),
      size: WindowSize.phone,
    );
    final bar = screen.first(ActionFoldHarness.kind);
    expect(bar.menus, 1);
    expect(bar.actionIds, ['create']);
    final frame = screen.first(PageFrameHarness.kind);
    // The menu goes after the main buttons of the first set of folding buttons,
    // and that set has no main buttons here.
    expect(frame.actionLabels, ['Інші дії', 'Оновити', 'Створити (Ins)']);
    await frame.touchMoreActions();
    final menu = frame.actionMenu;
    // «Відкрити» and «Скопіювати» have no button here and are not in this menu:
    // a screen without its own «⋮» still has to add one
    // (test/architecture/action_targets_test.dart).
    expect(menu.ids, ['post', 'unpost', 'test_mod.fill']);
    expect(menu.labelOf('post'), 'Провести');
    await menu.touchEntry('unpost');
    expect(log, ['unpost']);
  });

  testWidgets('a single action to fold stays a button, beside the screen\'s '
      '«⋮» too; two fold', (tester) async {
    Widget page({required bool ownMenu}) => ActionHost(
      actions: [
        _action([], 'post', 'Провести'),
        _action([], 'create', 'Створити', primary: true),
        _action([], 'open', 'Відкрити', key: AppCommands.open),
      ],
      child: PageFrame(
        title: 'Сторінка',
        actions: [
          ActionButtons(only: ownMenu ? const ['post', 'create'] : null),
          if (ownMenu) const ActionMoreButton(),
        ],
        child: const SizedBox.expand(),
      ),
    );
    // Every action is on a button: «Провести» and «Відкрити» are two, so they
    // fold.
    var screen = await _pump(
      tester,
      page(ownMenu: false),
      size: WindowSize.phone,
    );
    expect(screen.first(ActionFoldHarness.kind).actionIds, ['create']);

    // «Провести» alone stays a button, and the «⋮» of the screen keeps
    // «Відкрити» (as on a form that keeps «Записати» and «Провести» on a
    // phone).
    screen = await _pump(tester, page(ownMenu: true), size: WindowSize.phone);
    final bar = screen.first(ActionFoldHarness.kind);
    expect(bar.actionIds, ['post', 'create']);
    expect(bar.menus, 1);
    final frame = screen.first(PageFrameHarness.kind);
    await frame.openMoreActions();
    expect(frame.actionMenu.ids, ['open']);
  });

  testWidgets('outside a title bar — a card, a dialog — every button stays '
      'on a phone', (tester) async {
    final screen = await _pump(
      tester,
      ActionHost(
        actions: [
          _action([], 'back', 'Назад'),
          _action([], 'skip', 'Пропустити'),
          _action([], 'next', 'Далі', primary: true),
        ],
        child: const Align(child: ActionButtons()),
      ),
      size: WindowSize.phone,
    );
    expect(screen.first(ActionButtonsHarness.kind).labels, [
      'Назад',
      'Пропустити',
      'Далі',
    ]);
    expect(screen.has(ActionFoldHarness.kind), isFalse);
    expect(screen.moreActions.isShown, isFalse);
  });

  group('the entries of the screen\'s own', () {
    late List<String> log;
    setUp(() => log = []);

    List<ActionMenuEntry> extra() => [
      ActionMenuEntry(
        id: 'test-based-on',
        label: 'Ввести на підставі',
        icon: DsIcons.basedOn,
        children: [
          ActionMenuEntry(
            id: 'test-based-on-act',
            label: 'Акт',
            onPressed: () => log.add('based-on act'),
          ),
          const ActionMenuEntry(
            id: 'test-based-on-return',
            label: 'Повернення',
            disabledReason: 'Спершу запишіть документ',
          ),
        ],
      ),
      ActionMenuEntry(
        id: 'test_mod-xml',
        label: 'XML для ДПС',
        icon: DsIcons.code,
        onPressed: () => log.add('xml'),
      ),
      ActionMenuEntry(
        id: 'test-help',
        label: 'Довідка',
        icon: DsIcons.help,
        dividerBefore: true,
        onPressed: () => log.add('help'),
      ),
      const ActionMenuEntry(
        id: 'test-versions',
        label: 'Історія версій',
        disabledReason: 'Документ ще не записано',
      ),
    ];

    testWidgets('after the actions, in the same «⋮» — on the desktop and on '
        'a phone; a line where asked', (tester) async {
      for (final size in [const Size(1280, 700), WindowSize.phone]) {
        final screen = await _pump(
          tester,
          _journal(log, extra: extra()),
          size: size,
        );
        expect(screen.first(ActionFoldHarness.kind).menus, 1);
        final frame = screen.first(PageFrameHarness.kind);
        await frame.openMoreActions();
        final menu = frame.actionMenu;
        expect(menu.ids, [
          if (size == WindowSize.phone) ...['post', 'unpost', 'test_mod.fill'],
          'open',
          'copy',
        ], reason: '$size');
        expect(menu.extraIds, [
          'test-based-on',
          'test_mod-xml',
          'test-help',
          'test-versions',
        ]);
        expect(menu.dividers, 1);
        expect(menu.canChooseExtra('test-versions'), isFalse);
        expect(menu.extraTextsOf('test-versions'), [
          'Історія версій',
          'Документ ще не записано',
        ]);
        await menu.chooseExtra('test_mod-xml');
        await menu.keys.escape();
      }
      expect(log, ['xml', 'xml']);
    });

    testWidgets('an entry with a menu of its own opens it; a finger chooses '
        'there', (tester) async {
      final screen = await _pump(
        tester,
        _journal(log, extra: extra()),
        size: WindowSize.phone,
      );
      final frame = screen.first(PageFrameHarness.kind);
      await frame.touchMoreActions();
      await frame.actionMenu.touchExtra('test-based-on');
      final kinds = MenuHarness(tester);
      expect(kinds.labels.first, 'Акт');
      expect(kinds.item(const Key('test-based-on-return')).isEnabled, isFalse);
      await kinds.item(const Key('test-based-on-act')).touch();
      expect(log, ['based-on act']);
    });

    testWidgets('«⋮» is drawn for them alone, when every action has a '
        'button', (tester) async {
      final screen = await _pump(
        tester,
        ActionHost(
          actions: [_action(log, 'create', 'Створити', primary: true)],
          child: Row(
            children: [
              const ActionButtons(),
              ActionMoreButton(extra: extra()),
            ],
          ),
        ),
      );
      final more = screen.moreActions;
      expect(more.isShown, isTrue);
      final menu = await more.open();
      expect(menu.ids, isEmpty);
      expect(menu.extraIds.first, 'test-based-on');
      // The first entry has no line above it.
      expect(menu.dividers, 1);
      await menu.chooseExtra('test-help');
      expect(log, ['help']);
    });
  });
}
