// Drives the «Створити» block of a section's workplace.
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/sections/section_page/workspace_actions/workspace_actions.dart';

import '../../../../harness_core/harness.dart';

class WorkspaceActionsHarness extends Harness {
  WorkspaceActionsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<WorkspaceActionsHarness>(
    'блок «Створити»',
    _isBlock,
    WorkspaceActionsHarness.new,
  );

  static bool _isBlock(Widget w) => w is WorkspaceActions;

  /// The cards in their order.
  List<ActionTileHarness> get cards => all(ActionTileHarness.kind);

  /// The names of all actions, in order: the buttons and those behind «Ще N».
  List<String> get labels => [
    for (final a in widgetAs<WorkspaceActions>().actions) a.label,
  ];

  /// The names of the visible buttons.
  List<String> get shownLabels => [for (final c in cards) c.label];

  /// «Ще N» in the last cell; absent when every button fits.
  WidgetHarness get more =>
      byKey(WidgetHarness.kind, WorkspaceActionsState.moreKey);

  /// The text of «Ще N» as shown; `null` if every button fits.
  String? get moreLabel =>
      more.exists ? more.widgetAs<ActionTile>().label : null;

  /// Opens «Ще N»: the menu of the actions that did not fit.
  Future<MenuHarness> openMore() async {
    await more.click();
    return MenuHarness(tester);
  }

  /// The button names cut across a line (shorter than their own lines); «…»
  /// after the last allowed line is not a cut.
  List<String> get namesCutAcross => [
    for (final e
        in find
            .descendant(of: root, matching: find.byType(RichText))
            .evaluate())
      if (e.renderObject case final RenderParagraph p
          when p.hasSize &&
              p.size.width > 0 &&
              p.size.height + 0.5 < p.getMaxIntrinsicHeight(p.size.width))
        p.text.toPlainText(),
  ];

  /// Whether the buttons form the two-column grid of a phone.
  bool get isGrid =>
      byKey(WidgetHarness.kind, const Key('ws-actions-grid')).exists;

  /// Whether the buttons form a row that a finger scrolls sideways.
  bool get scrollsSideways => all(
    WidgetHarness.ofType<Scrollable>(),
  ).any((s) => s.widgetAs<Scrollable>().axisDirection == AxisDirection.right);

  /// Whether the buttons form the grid of a wider window: cells of the same
  /// width in columns.
  bool get isCells =>
      byKey(WidgetHarness.kind, const Key('ws-actions-cells')).exists;

  /// The cells seen: the buttons and «Ще N», in their order.
  List<Rect> get _cells => [
    for (final c in cards) c.rect,
    if (more.exists) more.rect,
  ];

  /// How many rows of cells there are.
  int get rowCount => _cells.map((r) => r.top).toSet().length;

  /// The cell widths rounded to a pixel (a single width means every cell is as
  /// wide as the others).
  Set<int> get cellWidths => {for (final r in _cells) r.width.round()};

  /// The heights of the cells.
  Set<double> get cellHeights => {for (final r in _cells) r.height};

  /// The title «Створити».
  WidgetHarness get title =>
      byKey(WidgetHarness.kind, const Key('ws-actions-title'));

  /// The card of the action [code] (key `ws-action-<code>`).
  ActionTileHarness card(String code) =>
      byKey(ActionTileHarness.kind, Key('ws-action-$code'));

  /// The label of the card that has the keyboard; `null` if none does.
  String? get focusedLabel {
    for (final c in cards) {
      if (c.hasFocus) return c.label;
    }
    return null;
  }

  /// The number of buttons in the first row.
  int get firstRowCount {
    final tops = [for (final c in cards) c.rect.top];
    return tops.where((t) => t == tops.first).length;
  }
}
