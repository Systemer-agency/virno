// Tests «⋮» as a cascade of a desktop form
// (`ActionMoreButton(cascading: true)`). It is the only menu of a document form
// and holds the actions no button draws and then the entries of the form. An
// entry with its own menu opens it beside itself (on hover, on a click or a
// touch); in a phone window, in place of the menu. Why an action cannot run is
// shown in the tooltip for the mouse and under the label for a finger. The
// actions and the entries are made up.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/action_buttons/action_buttons.dart';
import 'package:oblik/core/ui/actions/action_host/action_host.dart';
import 'package:oblik/core/ui/actions/action_menu/action_menu.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../../harness_core/harness.dart';
import '../../ds/gallery_harness.dart';

const _reason = 'Документ не проведено';

Widget _form(List<String> log) => InputModeScope(
  child: ActionHost(
    actions: [
      AppAction(
        id: 'save',
        label: 'Записати',
        shortcut: AppCommands.save,
        run: () async {
          log.add('save');
          return null;
        },
      ),
      AppAction(
        id: 'test_mod.fill',
        label: 'Заповнити',
        shortcut: AppCommands.copy,
        run: () async {
          log.add('test_mod.fill');
          return null;
        },
      ),
      AppAction(
        id: 'test_mod.undo',
        label: 'Відкотити',
        enabled: false,
        disabledReason: _reason,
        run: () async => null,
      ),
    ],
    child: Align(
      alignment: Alignment.topLeft,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          const ActionButtons(only: ['save']),
          ActionMoreButton(
            cascading: true,
            extra: [
              ActionMenuEntry(
                id: 'test-kinds',
                label: 'Ввести інше',
                icon: DsIcons.basedOn,
                dividerBefore: true,
                children: [
                  ActionMenuEntry(
                    id: 'test-kind-a',
                    label: 'Вид А',
                    hint: 'Підказка виду А',
                    onPressed: () => log.add('kind-a'),
                  ),
                  const ActionMenuEntry(id: 'test-kind-b', label: 'Вид Б'),
                ],
              ),
              ActionMenuEntry(
                id: 'test-help',
                label: 'Довідка',
                dividerBefore: true,
                onPressed: () => log.add('help'),
              ),
            ],
          ),
        ],
      ),
    ),
  ),
);

void main() {
  testWidgets('the mouse: the actions without a button, then the entries of '
      'the screen; a submenu opens on hovering and its entry runs', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpComponent(tester, _form(log));
    final menu = await screen.moreActions.openCascade();
    expect(menu.labels, [
      'Заповнити (F9)',
      'Відкотити',
      'Ввести інше',
      'Довідка',
    ]);
    expect(screen.hasId('action:test_mod.fill'), isTrue);
    expect(screen.hasId('action:test-kinds'), isTrue);
    expect(screen.hasId('action:test-help'), isTrue);
    // unavailable: the reason in the tooltip, not under the label
    expect(
      menu.item(const Key('action-menu-test_mod.undo')).isEnabled,
      isFalse,
    );
    expect(screen.hasTooltip(_reason), isTrue);
    expect(screen.hasText(_reason), isFalse);

    await menu.item(const Key('test-kinds')).hover();
    expect(menu.item(const Key('test-kind-a')).exists, isTrue);
    expect(screen.hasTooltip('Підказка виду А'), isTrue);
    expect(menu.item(const Key('test-kind-b')).isEnabled, isFalse);
    // A click on the submenu its hover has opened keeps it open.
    await menu.item(const Key('test-kinds')).click();
    expect(menu.item(const Key('test-kind-a')).exists, isTrue);
    await menu.item(const Key('test-kind-a')).click();
    expect(log, ['kind-a']);

    final again = await screen.moreActions.openCascade();
    await again.item(const Key('action-menu-test_mod.fill')).click();
    expect(log, ['kind-a', 'test_mod.fill']);
  });

  testWidgets('a finger: the labels without keys, the reason under the label; '
      'a touch opens the submenu and runs its entry', (tester) async {
    final log = <String>[];
    final screen = await pumpComponent(tester, _form(log));
    final menu = await screen.moreActions.touchOpenCascade();
    expect(menu.labels.first, 'Заповнити');
    expect(menu.item(const Key('action-menu-test_mod.undo')).texts, [
      'Відкотити',
      _reason,
    ]);
    await menu.item(const Key('test-kinds')).touch();
    await menu.item(const Key('test-kind-a')).touch();
    expect(log, ['kind-a']);
  });

  // There is no room beside a phone menu, so a submenu would not open on touch
  // («Ввести на підставі»).
  testWidgets('a phone: a touch opens the menu of an entry in the place of '
      '«⋮», whole in the window', (tester) async {
    final log = <String>[];
    final screen = await pumpComponent(
      tester,
      _form(log),
      window: WindowSize.phone,
    );
    var menu = await screen.moreActions.touchOpenCascade();
    expect(menu.labels, contains('Ввести інше'));
    await menu.item(const Key('test-kinds')).touch();
    menu = MenuHarness(tester);
    expect(menu.labels, ['Вид А', 'Вид Б']);
    final kind = menu.item(const Key('test-kind-a'));
    expect(kind.rect.left, greaterThanOrEqualTo(0));
    expect(kind.rect.right, lessThanOrEqualTo(WindowSize.phone.width));
    await kind.touch();
    expect(log, ['kind-a']);
  });

  testWidgets('one «⋮»: the actions it shows have their target in it', (
    tester,
  ) async {
    final screen = await pumpComponent(tester, _form(<String>[]));
    expect(screen.first(ActionHostHarness.kind).keyedWithoutTarget, isEmpty);
  });
}
