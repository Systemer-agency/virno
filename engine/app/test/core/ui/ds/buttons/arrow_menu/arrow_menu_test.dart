// Tests `ArrowMenu` («Стрілки»): a popup menu opened by a click works from the
// keyboard (↓ / ↑ move through the entries, Enter runs one, Esc closes the
// menu), also with the keys the app has in a browser. There the arrows scroll,
// and without `ArrowMenu` a plain `PopupMenuButton` opened by a click, such as
// the user menu, answers neither ↓ nor Enter.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _button = Key('menu-button');

List<PopupMenuEntry<String>> _entries() => const [
  PopupMenuItem(
    key: Key('title'),
    enabled: false,
    child: Text('Користувач: Jane Doe'),
  ),
  PopupMenuItem(value: 'one', child: Text('Перший')),
  PopupMenuDivider(),
  PopupMenuItem(value: 'two', child: Text('Другий')),
  PopupMenuItem(value: 'three', child: Text('Третій')),
];

/// A menu button that adds the chosen value to [chosen]; with [arrows] its
/// entries are inside an [ArrowMenu], otherwise they are used as they are.
Future<ScreenHarness> _pump(
  WidgetTester tester,
  List<String> chosen, {
  required bool arrows,
  String? current,
  Map<ShortcutActivator, Intent>? shortcuts = webShortcuts,
}) => pumpComponent(
  tester,
  PopupMenuButton<String>(
    key: _button,
    onSelected: chosen.add,
    itemBuilder: (_) => arrows
        ? [ArrowMenu(entries: _entries(), initialValue: current)]
        : _entries(),
    child: const Padding(padding: EdgeInsets.all(8), child: Text('Меню')),
  ),
  shortcuts: shortcuts,
);

Future<MenuHarness> _open(ScreenHarness screen) async {
  await screen.byKey(WidgetHarness.kind, _button).tap();
  return MenuHarness(screen.tester);
}

void main() {
  testWidgets('a plain popup menu opened by a click does not answer the '
      'arrows of the web (what ArrowMenu is for)', (tester) async {
    final chosen = <String>[];
    final screen = await _pump(tester, chosen, arrows: false);
    final menu = await _open(screen);
    await menu.keys.arrowDown();
    await menu.keys.enter();
    expect(chosen, isEmpty);
    expect(menu.isOpen, isTrue);
  });

  testWidgets('opened by a click, the keyboard is in the menu: ↓ steps onto '
      'the first entry, the disabled one and the divider are skipped', (
    tester,
  ) async {
    final chosen = <String>[];
    final screen = await _pump(tester, chosen, arrows: true);
    await _open(screen);
    final menu = screen.arrowMenu;
    expect(menu.entryCount, 5);
    expect(menu.hasFocusInside, isTrue);
    await menu.keys.arrowDown();
    await menu.keys.enter();
    expect(chosen, ['one']);
  });

  testWidgets('↓ ↓ ↓ ↑ Enter runs the second item; ↑ on the first stays', (
    tester,
  ) async {
    final chosen = <String>[];
    final screen = await _pump(tester, chosen, arrows: true);
    var menu = await _open(screen);
    for (var i = 0; i < 3; i++) {
      await menu.keys.arrowDown();
    }
    await menu.keys.arrowUp();
    await menu.keys.enter();
    expect(chosen, ['two']);

    menu = await _open(screen);
    await menu.keys.arrowDown();
    await menu.keys.arrowUp();
    await menu.keys.arrowUp();
    await menu.keys.enter();
    expect(chosen, ['two', 'one']);
  });

  testWidgets('Esc closes the menu without a choice', (tester) async {
    final chosen = <String>[];
    final screen = await _pump(tester, chosen, arrows: true);
    final menu = await _open(screen);
    await menu.keys.escape();
    expect(menu.isOpen, isFalse);
    expect(chosen, isEmpty);
  });

  testWidgets('the same with the keys of the desktop client', (tester) async {
    final chosen = <String>[];
    final screen = await _pump(tester, chosen, arrows: true, shortcuts: null);
    final menu = await _open(screen);
    await menu.keys.arrowDown();
    await menu.keys.arrowDown();
    await menu.keys.enter();
    expect(chosen, ['two']);
  });

  testWidgets('a menu of a choice opens on the current value: highlighted, '
      'the keyboard on it, the arrows go on from it (KB2, the organization)', (
    tester,
  ) async {
    final chosen = <String>[];
    final screen = await _pump(tester, chosen, arrows: true, current: 'two');
    var menu = await _open(screen);
    var arrows = screen.arrowMenu;
    expect(arrows.currentText, 'Другий');
    expect(arrows.hasFocusOnCurrent, isTrue);
    await menu.keys.enter();
    expect(chosen, ['two']);

    menu = await _open(screen);
    await menu.keys.arrowDown();
    await menu.keys.enter();
    expect(chosen, ['two', 'three']);

    menu = await _open(screen);
    arrows = screen.arrowMenu;
    expect(arrows.hasFocusOnCurrent, isTrue);
    await menu.keys.arrowUp();
    await menu.keys.enter();
    expect(chosen, ['two', 'three', 'one'], reason: 'the divider is skipped');
  });

  testWidgets('no current value: nothing highlighted, ↓ to the first item', (
    tester,
  ) async {
    final chosen = <String>[];
    final screen = await _pump(tester, chosen, arrows: true, current: 'none');
    final menu = await _open(screen);
    expect(screen.arrowMenu.currentText, isNull);
    await menu.keys.arrowDown();
    await menu.keys.enter();
    expect(chosen, ['one']);
  });

  testWidgets('the current value in the keys of the desktop client too', (
    tester,
  ) async {
    final chosen = <String>[];
    final screen = await _pump(
      tester,
      chosen,
      arrows: true,
      current: 'three',
      shortcuts: null,
    );
    final menu = await _open(screen);
    await menu.keys.arrowUp();
    await menu.keys.enter();
    expect(chosen, ['two']);
  });
}
