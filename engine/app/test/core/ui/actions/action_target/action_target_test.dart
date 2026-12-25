// ActionTarget: a screen's own button counts as the target of its actions, so
// «⋮» does not repeat them.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/action_host/action_host.dart';
import 'package:oblik/core/ui/actions/action_menu/action_menu.dart';
import 'package:oblik/core/ui/actions/action_target/action_target.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

Future<ScreenHarness> _pump(WidgetTester tester, {required bool target}) async {
  const print = Icon(DsIcons.print);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: ActionHost(
          actions: [
            AppAction(
              id: 'print',
              label: 'Друк',
              shortcut: AppCommands.print,
              run: () async => null,
            ),
          ],
          child: Row(
            children: [
              if (target)
                const ActionTarget(ids: {'print'}, child: print)
              else
                print,
              const ActionMoreButton(),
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
  testWidgets('the print button of its own is the target of «Друк»', (
    tester,
  ) async {
    final screen = await _pump(tester, target: true);
    expect(screen.first(ActionTargetHarness.kind).ids, {'print'});
    expect(screen.first(ActionHostHarness.kind).withoutTarget, isEmpty);
    expect(screen.moreActions.isShown, isFalse);
  });

  testWidgets('without it «⋮» offers «Друк»', (tester) async {
    final screen = await _pump(tester, target: false);
    expect(screen.moreActions.isShown, isTrue);
    final menu = await screen.moreActions.open();
    expect(menu.ids, ['print']);
    expect(menu.labelOf('print'), 'Друк (Ctrl+P)');
  });
}
