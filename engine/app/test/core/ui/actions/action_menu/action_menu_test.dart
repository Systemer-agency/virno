// The «⋮» of the actions no button draws, and the action menu: every action
// with a key has a target that a finger can reach.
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

import '../../../../harness_core/harness.dart';

List<AppAction> _actions(List<String> log) => [
  AppAction(
    id: 'create',
    label: 'Створити',
    shortcut: AppCommands.create,
    primary: true,
    run: () async {
      log.add('create');
      return null;
    },
  ),
  AppAction(
    id: 'open',
    label: 'Відкрити',
    shortcut: AppCommands.open,
    run: () async {
      log.add('open');
      return null;
    },
  ),
  AppAction(
    id: 'copy',
    label: 'Скопіювати',
    shortcut: AppCommands.copy,
    enabled: false,
    disabledReason: 'Документи цього виду не копіюються',
    run: () async {
      log.add('copy');
      return null;
    },
  ),
  AppAction(
    id: 'refresh',
    label: 'Оновити',
    shortcut: AppCommands.refresh,
    run: () async {
      log.add('refresh');
      return null;
    },
  ),
];

/// Pumps a host with «Створити» on a button, «Оновити» on its own icon
/// ([ActionTarget]), «Відкрити» and «Скопіювати» on no button, and «⋮» unless
/// [more] is `false`; [only] works as in [ActionButtons].
Future<ScreenHarness> _pump(
  WidgetTester tester,
  List<String> log, {
  bool more = true,
  List<String>? only = const ['create'],
}) async {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      builder: (context, child) => InputModeScope(child: child!),
      home: Scaffold(
        body: ActionHost(
          actions: _actions(log),
          child: Row(
            children: [
              if (more) const ActionMoreButton(),
              ActionButtons(only: only),
              ActionTarget(
                ids: const {'refresh'},
                child: IconButton(
                  tooltip: 'Оновити',
                  onPressed: () => log.add('refresh'),
                  icon: const Icon(DsIcons.refresh),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
  await HarnessSettle.run(tester);
  return ScreenHarness(tester);
}

void main() {
  testWidgets('«⋮» holds the actions without a button, in their order', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await _pump(tester, log);
    final host = screen.first(ActionHostHarness.kind);
    expect(host.keyedWithoutTarget, isEmpty);
    final more = screen.first(ActionMoreButtonHarness.kind);
    expect(more.isShown, isTrue);
    final menu = await more.open();
    expect(menu.ids, ['open', 'copy']);
    expect(menu.labelOf('open'), 'Відкрити (F2)');
    expect(menu.canRun('open'), isTrue);
    // A finger has no tooltip: the reason is under the label.
    expect(menu.canRun('copy'), isFalse);
    expect(menu.reasonOf('copy'), 'Документи цього виду не копіюються');
    await menu.choose('open');
    expect(log, ['open']);
  });

  testWidgets('without «⋮» the actions with only a key are seen', (
    tester,
  ) async {
    final screen = await _pump(tester, [], more: false);
    final host = screen.first(ActionHostHarness.kind);
    expect(host.keyedWithoutTarget, ['open', 'copy']);
    expect(host.withoutTarget, ['open', 'copy']);
  });

  testWidgets('every action on a button: no «⋮»', (tester) async {
    final screen = await _pump(tester, [], only: null);
    expect(screen.moreActions.isShown, isFalse);
    expect(screen.first(ActionHostHarness.kind).withoutTarget, isEmpty);
  });

  testWidgets('a finger: the entries without keys, chosen by a touch', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await _pump(tester, log);
    final menu = await screen.moreActions.touchOpen();
    expect(menu.labelOf('open'), 'Відкрити');
    await menu.touchEntry('open');
    expect(log, ['open']);
  });
}
