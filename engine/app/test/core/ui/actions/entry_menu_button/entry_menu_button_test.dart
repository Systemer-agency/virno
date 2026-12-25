// EntryMenuButton: «label ▾» opens the menu of its entries under itself,
// for the mouse and for the keyboard («На підставі ▾»).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/action_menu/action_menu.dart';
import 'package:oblik/core/ui/actions/entry_menu_button/entry_menu_button.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

Future<EntryMenuButtonHarness> _pump(
  WidgetTester tester, {
  required List<ActionMenuEntry> entries,
  String? disabledReason,
  Alignment alignment = Alignment.topLeft,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: Align(
          alignment: alignment,
          child: EntryMenuButton(
            id: 'based-on',
            label: 'На підставі',
            icon: DsIcons.basedOn,
            tooltip: 'Ввести на підставі (Alt+B)',
            disabledReason: disabledReason,
            entries: entries,
          ),
        ),
      ),
    ),
  );
  await HarnessSettle.run(tester);
  return ScreenHarness(tester).first(EntryMenuButtonHarness.kind);
}

void main() {
  testWidgets('a click opens the entries under the button; the keyboard '
      'walks them, Enter chooses', (tester) async {
    final chosen = <String>[];
    final button = await _pump(
      tester,
      entries: [
        ActionMenuEntry(
          id: 'kind-a',
          label: 'Реалізація',
          onPressed: () => chosen.add('a'),
        ),
        ActionMenuEntry(
          id: 'kind-b',
          label: 'Надходження на рахунок',
          onPressed: () => chosen.add('b'),
        ),
      ],
    );
    expect(button.label, contains('На підставі'));
    expect(button.tooltip, 'Ввести на підставі (Alt+B)');
    final menu = await button.openMenu();
    expect(menu.labels, ['Реалізація', 'Надходження на рахунок']);
    // Under the button, not over it.
    expect(
      menu.item(const Key('kind-a')).rect.top,
      greaterThanOrEqualTo(button.rect.bottom - 1),
    );
    await menu.keys.arrowDown();
    await menu.keys.arrowDown();
    await menu.keys.enter();
    expect(chosen, ['b']);
    expect(menu.isOpen, isFalse);
  });

  // A button in the right half opens its menu under itself, along its right
  // edge: at the right end of a title bar, a menu opened at the bottom left
  // corner of the button grows to the left of it, beside the button.
  testWidgets('a button in the right half: the menu under it, along its '
      'right edge', (tester) async {
    final button = await _pump(
      tester,
      alignment: Alignment.topRight,
      entries: [
        ActionMenuEntry(id: 'kind-a', label: 'Реалізація', onPressed: () {}),
      ],
    );
    final menu = await button.openMenu();
    final item = menu.item(const Key('kind-a')).rect;
    expect(item.top, greaterThanOrEqualTo(button.rect.bottom - 1));
    expect(item.right, lessThanOrEqualTo(button.rect.right + 1));
    expect(item.right, greaterThan(button.rect.left));
  });

  testWidgets('unavailable: disabled, the reason in its tooltip', (
    tester,
  ) async {
    final button = await _pump(
      tester,
      disabledReason: 'Спершу запишіть документ',
      entries: [
        ActionMenuEntry(id: 'kind-a', label: 'Реалізація', onPressed: () {}),
      ],
    );
    expect(button.isEnabled, isFalse);
    expect(button.tooltip, 'Спершу запишіть документ');
  });

  testWidgets('no entry can be chosen: disabled', (tester) async {
    final button = await _pump(
      tester,
      entries: const [ActionMenuEntry(id: 'kind-a', label: 'Реалізація')],
    );
    expect(button.isEnabled, isFalse);
  });
}
