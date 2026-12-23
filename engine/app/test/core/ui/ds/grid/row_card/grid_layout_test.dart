// `GridLayout`, `resolveGridLayout`, `GridLayoutChoice` and the switch «Таблиця
// / Картки»: «авто» is cards on a phone and a table wider; the picked layout is
// kept per grid on the device.
import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  test('«авто» — cards below the phone breakpoint, a table from it on', () {
    expect(resolveGridLayout(GridLayout.auto, 390), GridLayout.cards);
    expect(
      resolveGridLayout(GridLayout.auto, DsBreakpoint.phone - 1),
      GridLayout.cards,
    );
    expect(
      resolveGridLayout(GridLayout.auto, DsBreakpoint.phone),
      GridLayout.table,
    );
    expect(resolveGridLayout(GridLayout.auto, 820), GridLayout.table);
    expect(resolveGridLayout(GridLayout.table, 390), GridLayout.table);
    expect(resolveGridLayout(GridLayout.cards, 1920), GridLayout.cards);
    expect(GridLayout.parse('cards'), GridLayout.cards);
    expect(GridLayout.parse('table'), GridLayout.table);
    expect(GridLayout.parse('stacked'), GridLayout.auto);
    expect(GridLayout.parse(null), GridLayout.auto);
  });

  test('the choice is kept per grid; the default is not written', () {
    final store = MemoryKeyValueStore();
    final key = GridLayoutChoice.storeKey('journal.x');
    expect(key, 'ui.gridLayout.journal.x');
    final choice = GridLayoutChoice(prefsId: 'journal.x', store: store);
    var changes = 0;
    choice.addListener(() => changes++);
    expect(choice.value, GridLayout.auto);
    expect(choice.resolve(390), GridLayout.cards);

    // On a phone the user picks the table, and the choice is kept.
    choice.choose(GridLayout.table, 390);
    expect(choice.value, GridLayout.table);
    expect(store.getString(key), 'table');
    expect(changes, 1);

    // Another grid still has the default layout, and the same grid opened again
    // keeps the table.
    expect(
      GridLayoutChoice(prefsId: 'other', store: store).value,
      GridLayout.auto,
    );
    expect(
      GridLayoutChoice(prefsId: 'journal.x', store: store).value,
      GridLayout.table,
    );

    // Cards are what «авто» shows on a phone, so choosing them restores the
    // default and keeps nothing: the phone turned on its side follows «авто»
    // again.
    choice.choose(GridLayout.cards, 390);
    expect(choice.value, GridLayout.auto);
    expect(store.getString(key), isNull);
    expect(choice.resolve(844), GridLayout.table);
    expect(changes, 2);

    // Picking what is shown changes nothing.
    choice.choose(GridLayout.table, 1280);
    expect(changes, 2);
  });

  test('a grid with a default of its own; no id — not kept', () {
    final store = MemoryKeyValueStore();
    final forced = GridLayoutChoice(
      prefsId: 'wide',
      store: store,
      initial: GridLayout.cards,
    );
    expect(forced.resolve(1280), GridLayout.cards);
    forced.choose(GridLayout.table, 1280);
    expect(store.getString(GridLayoutChoice.storeKey('wide')), 'table');
    forced.choose(GridLayout.cards, 1280);
    expect(forced.value, GridLayout.cards);
    expect(store.getString(GridLayoutChoice.storeKey('wide')), isNull);

    final loose = GridLayoutChoice(store: store)
      ..choose(GridLayout.cards, 1280);
    expect(loose.value, GridLayout.cards);
    expect(store.getString(GridLayoutChoice.storeKey('null')), isNull);
  });

  testWidgets('the switch is one icon button of the size of a field that '
      'offers the other layout and keeps the one picked', (tester) async {
    final semantics = tester.ensureSemantics();
    final store = MemoryKeyValueStore();
    final choice = GridLayoutChoice(prefsId: 'goods', store: store);
    final screen = await pumpComponent(
      tester,
      GridLayoutToggle(choice: choice, width: 390),
    );
    final toggle = screen.first(GridLayoutToggleHarness.kind);
    expect(toggle.shown, 'Картки');
    expect(toggle.tooltip, 'Показати таблицею');
    expect(toggle.button.rect.size, const Size.square(DsSize.control));
    expect(screen.hasId('grid:goods/header/layout'), isTrue);
    expect(
      screen.byId(ButtonHarness.kind, 'action:grid-layout.goods'),
      isShown,
    );

    await toggle.table();
    expect(toggle.shown, 'Таблиця');
    expect(toggle.tooltip, 'Показати картками');
    expect(choice.value, GridLayout.table);
    expect(store.getString(GridLayoutChoice.storeKey('goods')), 'table');

    await toggle.touchCards();
    expect(toggle.shown, 'Картки');
    expect(store.getString(GridLayoutChoice.storeKey('goods')), isNull);
    semantics.dispose();
  });

  testWidgets('on a wide grid «авто» shows the table', (tester) async {
    final choice = GridLayoutChoice();
    final screen = await pumpComponent(
      tester,
      GridLayoutToggle(choice: choice, width: 1280),
    );
    final toggle = screen.first(GridLayoutToggleHarness.kind);
    expect(toggle.shown, 'Таблиця');
    await toggle.cards();
    expect(toggle.shown, 'Картки');
    expect(choice.value, GridLayout.cards);
  });
}
