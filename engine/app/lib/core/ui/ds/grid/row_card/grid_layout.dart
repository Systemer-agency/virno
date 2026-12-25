/// How a grid lays out its rows: as a table or as cards. This is a mode of the
/// same grid, not a different one: data, columns, state and keys stay, and only
/// the look of a row changes.
library;

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../storage/key_value_store.dart';
import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_tokens.dart';

/// The layout of a grid's rows.
enum GridLayout {
  /// Cards on a phone, a table wider ([resolveGridLayout]).
  auto,

  /// Rows of cells under a header.
  table,

  /// A card per row.
  cards;

  /// The layout kept in the store as its `name`; [auto] for anything else.
  static GridLayout parse(String? wire) => switch (wire) {
    'table' => table,
    'cards' => cards,
    _ => auto,
  };
}

/// Resolves [layout] for a grid [width] wide: [GridLayout.auto] means cards
/// below `DsBreakpoint.phone` (600) and a table from that width up (a tablet
/// reads a table better); the other two stay as they are. Never returns
/// [GridLayout.auto].
GridLayout resolveGridLayout(GridLayout layout, double width) =>
    switch (layout) {
      GridLayout.auto =>
        DsBreakpoint.isPhone(width) ? GridLayout.cards : GridLayout.table,
      _ => layout,
    };

/// The layout the user chose for one grid on this device, kept in the browser
/// store ([KeyValueStore], localStorage) under [storeKey]`(prefsId)`. A phone
/// and a desktop working with the same database each keep their own choice («на
/// пристрої»).
///
/// The grid owns it (one per grid, created in its `State`), listens to it and
/// lays out its rows by [resolve]; [GridLayoutToggle] changes it. Without a
/// [prefsId] or a [store] the choice lasts only as long as the grid.
class GridLayoutChoice extends ChangeNotifier
    implements ValueListenable<GridLayout> {
  /// [initial] is the grid's own default (`GridLayout.auto` unless the grid
  /// says otherwise); a stored choice overrides it.
  GridLayoutChoice({
    this.prefsId,
    KeyValueStore? store,
    GridLayout initial = GridLayout.auto,
  }) : _store = store,
       _initial = initial,
       _value = _read(store, prefsId) ?? initial;

  /// The storage key of the choice for grid [prefsId]: `ui.gridLayout.<id>`.
  /// The id is the same as that of the grid's sort order
  /// (`DenseTable.sortPrefsId`, `ListBuilder.id`) or its table.
  static String storeKey(String prefsId) => 'ui.gridLayout.$prefsId';

  /// The grid this choice belongs to; `null` if the choice is not stored.
  final String? prefsId;
  final KeyValueStore? _store;
  final GridLayout _initial;
  GridLayout _value;

  static GridLayout? _read(KeyValueStore? store, String? id) {
    if (store == null || id == null) return null;
    final raw = store.getString(storeKey(id));
    return raw == null ? null : GridLayout.parse(raw);
  }

  /// The current choice: [GridLayout.auto] or a layout the user picked.
  @override
  GridLayout get value => _value;

  set value(GridLayout next) {
    if (next == _value) return;
    _value = next;
    final store = _store;
    final id = prefsId;
    if (store != null && id != null) {
      final wire = next == _initial ? null : next.name;
      // The store applies the value immediately; as with the other client
      // preferences, the write is not awaited.
      unawaited(
        wire == null
            ? store.remove(storeKey(id))
            : store.setString(storeKey(id), wire),
      );
    }
    notifyListeners();
  }

  /// The layout the grid shows at [width] ([debugForced] in a test that
  /// runs the scenarios of a grid in one layout).
  GridLayout resolve(double width) =>
      debugForced ?? resolveGridLayout(_value, width);

  /// Forces every grid into this layout regardless of the choice and width, so
  /// that the same harness scenarios can run in the cards layout and show that
  /// it is the same grid. `null` follows the choice.
  @visibleForTesting
  static GridLayout? debugForced;

  /// Records that the user picked [shown] at [width] (with the toggle). If the
  /// grid's default would show that layout there anyway, the choice reverts to
  /// the default, so a phone turned sideways still follows it; any other layout
  /// is stored.
  void choose(GridLayout shown, double width) {
    value = resolveGridLayout(_initial, width) == shown ? _initial : shown;
  }
}

/// The grid's «Таблиця / Картки» switch: a small, field-sized icon button
/// ([DsSize.control]) that offers the *other* layout. Its icon and tooltip
/// describe the layout it switches to: «Показати картками» over a table,
/// «Показати таблицею» over the cards. It reads the layout [choice] resolves to
/// at [width] (the window width the grid lays itself out by) and stores the one
/// picked ([GridLayoutChoice.choose]). It appears at every screen width,
/// desktop included: a table of 22 columns may read better as cards.
///
/// The grid places it itself, in the same spot on every screen: the right
/// corner of the column header in the table layout, the end of the card bar in
/// the cards layout (`DenseTable`, `TableSectionGrid`).
///
/// Semantics: when the choice has an id, there is a node
/// `grid:<prefsId>/header/layout` (beside the column labels) that holds the
/// button named by its tooltip, `action:grid-layout.<prefsId>` ([buttonKeyOf]).
/// The id keeps it unique on a screen with several grids (a form with two
/// tables, an explanation card over it). For a choice without an id the button
/// is `action:grid-layout`. It is a button for the mouse and the finger: Tab
/// skips it, going from the screen's buttons straight into its table, and a
/// click leaves the focus where it was.
class GridLayoutToggle extends StatelessWidget {
  const GridLayoutToggle({
    super.key,
    required this.choice,
    required this.width,
  });

  final GridLayoutChoice choice;

  /// The width of the window the grid lays itself out by.
  final double width;

  /// The key of the button of grid [prefsId] (`action:<key>` in the semantics
  /// tree): `grid-layout.<prefsId>`, or `grid-layout` without one. A character
  /// that the identifier scheme does not accept becomes «-».
  static Key buttonKeyOf(String? prefsId) => Key(switch (prefsId) {
    null => 'grid-layout',
    final id =>
      'grid-layout.${id.replaceAll(RegExp(r'[^A-Za-z0-9_.\-]'), '-')}',
  });

  /// The name of each layout.
  static const labels = {
    GridLayout.table: 'Таблиця',
    GridLayout.cards: 'Картки',
  };

  /// The tooltip, and also the name, of the button that switches to a layout.
  static const tooltips = {
    GridLayout.table: 'Показати таблицею',
    GridLayout.cards: 'Показати картками',
  };

  /// The icon of each layout, on the button that switches to it.
  static const icons = {
    GridLayout.table: DsIcons.rows,
    GridLayout.cards: DsIcons.cards,
  };

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: choice,
    builder: (context, _) {
      final other = choice.resolve(width) == GridLayout.cards
          ? GridLayout.table
          : GridLayout.cards;
      return withSemanticsId(
        switch (choice.prefsId) {
          final id? => 'grid:$id/header/layout',
          null => null,
        },
        ToolbarIconButton(
          key: buttonKeyOf(choice.prefsId),
          icon: icons[other]!,
          tooltip: tooltips[other]!,
          inTabOrder: false,
          onPressed: () => choice.choose(other, width),
        ),
      );
    },
  );
}
