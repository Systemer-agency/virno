import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `ArrowMenu`: the entries of an open popup menu that the keyboard walks
/// (it lives in the overlay, as the menu does).
class ArrowMenuHarness extends Harness {
  ArrowMenuHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ArrowMenuHarness>(
    'меню зі стрілками',
    _isArrowMenu,
    ArrowMenuHarness.new,
  );

  static bool _isArrowMenu(Widget w) => w is ArrowMenu;

  /// How many entries the menu holds (items and dividers).
  int get entryCount => widgetAs<ArrowMenu<Object?>>().entries.length;

  /// Whether the keyboard is inside the menu (on its start or an entry).
  bool get hasFocusInside => _focusUnder((w) => w is ArrowMenu);

  /// The text of the current entry (`initialValue`), highlighted; `null`
  /// when the menu has none.
  String? get currentText {
    final hits = keyed(ArrowMenu.currentKey).evaluate();
    if (hits.isEmpty) return null;
    return textsUnder(hits.first).join(' ');
  }

  /// Whether the keyboard focus is on the current entry.
  bool get hasFocusOnCurrent =>
      _focusUnder((w) => w.key == ArrowMenu.currentKey);

  bool _focusUnder(bool Function(Widget) test) {
    final focused = FocusManager.instance.primaryFocus?.context;
    if (focused == null) return false;
    var inside = false;
    focused.visitAncestorElements((e) {
      inside = test(e.widget);
      return !inside;
    });
    return inside;
  }
}

extension ArrowMenuLookup on Harness {
  /// The open menu whose entries the keyboard moves through.
  ArrowMenuHarness get arrowMenu => screen.first(ArrowMenuHarness.kind);
}
