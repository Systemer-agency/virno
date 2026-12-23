import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `ActionTile`, a «Створити» button on a section workplace.
class ActionTileHarness extends Harness {
  ActionTileHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ActionTileHarness>(
    'картка «Створити»',
    _isTile,
    ActionTileHarness.new,
  );

  static bool _isTile(Widget w) => w is ActionTile && !w.more;

  ActionTile get _tile => widgetAs<ActionTile>();

  String get label => _tile.label;
  String? get hint => _tile.hint;

  /// The key drawn in the corner; `null` if none (no key, or a finger).
  String? get shownKey {
    final key = _tile.shortcut;
    if (key == null) return null;
    return texts.contains(key) ? key : null;
  }

  /// The label the screen reader reads.
  String get semanticLabel =>
      all(WidgetHarness.ofType<Semantics>())
          .map((s) => s.widgetAs<Semantics>().properties.label)
          .whereType<String>()
          .firstOrNull ??
      '';

  /// The height of the button.
  double get height => size.height;

  /// The tooltip (the name and the line under it); `null` if none.
  String? get tooltip =>
      all(WidgetHarness.ofType<Tooltip>())
          .map((t) => t.widgetAs<Tooltip>().message)
          .firstOrNull;

  /// The main action of the area: a tonal button.
  bool get isPrimary => _tile.primary;

  /// Whether the name ends with «…»: the button is narrower than it.
  bool get isNameCut {
    final text = find.descendant(of: root, matching: find.text(label)).first;
    final paragraph = tester.renderObject<RenderParagraph>(text);
    return paragraph.didExceedMaxLines;
  }

  /// The width the cell leaves around its name as laid out: the cell width
  /// minus the width of the name box.
  double get roomAroundName {
    final text = find.descendant(of: root, matching: find.text(label)).first;
    return size.width - tester.getSize(text).width;
  }

  /// The width around the name that the grid reckons with
  /// ([ActionTile.chrome]) for this cell.
  double get reckonedRoomAroundName =>
      ActionTile.chrome(element, key: shownKey, hasIcon: _tile.showIcon);

  /// The maximum number of lines for the name.
  int? get nameMaxLines => tester
      .widget<Text>(find.descendant(of: root, matching: find.text(label)).first)
      .maxLines;
}
