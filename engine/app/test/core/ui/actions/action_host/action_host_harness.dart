import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/action_buttons/action_buttons.dart';
import 'package:oblik/core/ui/actions/action_host/action_host.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';

import '../../../../harness_core/harness.dart';

/// Pumps a small screen for the action tests: an [ActionHost] with [actions],
/// its [ActionButtons], a text field «Коментар» and a focused three-row
/// [DenseTable]. [outer] holds the actions of a second host around the screen
/// (a key that the inner host does not consume reaches it); [only] works as in
/// [ActionButtons].
Future<ScreenHarness> pumpActionScreen(
  WidgetTester tester,
  List<AppAction> actions, {
  List<AppAction> outer = const [],
  List<String>? only,
}) async {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  Widget screen = ActionHost(
    actions: actions,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ActionButtons(only: only),
        const TextField(decoration: InputDecoration(labelText: 'Коментар')),
        Expanded(
          child: DenseTable<String>(
            rows: const ['Перший', 'Другий', 'Третій'],
            autofocus: true,
            columns: [GridColumn(id: 'name', label: 'Назва', value: (r) => r)],
          ),
        ),
      ],
    ),
  );
  if (outer.isNotEmpty) screen = ActionHost(actions: outer, child: screen);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(body: screen),
    ),
  );
  await HarnessSettle.run(tester);
  return ScreenHarness(tester);
}

/// Pumps the same screen with the actions built in `build` from a state that
/// the actions themselves change: [actions] gets `rebuild`, the `setState` of
/// the screen (an action of a wizard turns «Далі» into «Створити»). [pending]
/// is `ActionHost.pending`: the refresh of that state still on its way.
Future<ScreenHarness> pumpActionScreenOf(
  WidgetTester tester,
  List<AppAction> Function(void Function(VoidCallback change) rebuild)
  actions, {
  Future<void>? Function()? pending,
}) async {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: StatefulBuilder(
          builder: (context, setState) => ActionHost(
            actions: actions(setState),
            pending: pending,
            child: const Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                ActionButtons(),
                TextField(decoration: InputDecoration(labelText: 'Коментар')),
              ],
            ),
          ),
        ),
      ),
    ),
  );
  await HarnessSettle.run(tester);
  return ScreenHarness(tester);
}

/// `ActionHost`: the actions of a screen, their keys and the busy state.
class ActionHostHarness extends Harness {
  ActionHostHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ActionHostHarness>(
    'дії екрана',
    _isActionHost,
    ActionHostHarness.new,
  );

  static bool _isActionHost(Widget w) => w is ActionHost;

  ActionHostState get _state => stateAs<ActionHostState>();

  /// The ids of the actions, in order.
  List<String> get ids => [for (final a in _state.actions) a.id];

  /// Whether an action is running.
  bool get isBusy => _state.busy;

  /// The id of the running action.
  String? get busyId => _state.busyId;

  /// The ids of the actions that no button and no entry of a menu draws
  /// on the screen (`ActionHostState.withoutTarget`).
  List<String> get withoutTarget => [
    for (final a in _state.withoutTarget()) a.id,
  ];

  /// The same for the actions with a key: what only the keyboard reaches (there
  /// must be none).
  List<String> get keyedWithoutTarget => [
    for (final a in _state.withoutTarget())
      if (a.shortcut != null) a.id,
  ];

  /// The buttons of the actions under the host.
  ActionButtonsHarness get buttons => first(ActionButtonsHarness.kind);

  /// Runs the action [id] the way a double click of a row does
  /// (`ActionHostState.run`), without settling: the test decides when.
  Future<void> runById(String id) async {
    // Not awaited: an action may wait for the test (a dialog, a future).
    _state.run(id).ignore();
    await tester.pump();
  }
}
