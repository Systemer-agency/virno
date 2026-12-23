import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `GridSortArrow`: the ↑ / ↓ next to the label of the sorted column.
class GridSortArrowHarness extends Harness {
  GridSortArrowHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridSortArrowHarness>(
    'стрілка сортування',
    _isArrow,
    GridSortArrowHarness.new,
  );

  static bool _isArrow(Widget w) => w is GridSortArrow;

  bool get ascending => widgetAs<GridSortArrow>().ascending;

  Icon get _icon => first(WidgetHarness.ofType<Icon>()).widgetAs<Icon>();

  /// The icon shown (↑ or ↓).
  IconData? get icon => _icon.icon;

  /// Its size (`DsGrid.sortArrowSize`).
  double? get iconSize => _icon.size;

  /// The sort key number shown by the arrow, `null` if none.
  int? get rank {
    final digit = keyed(GridSortArrow.rankKey);
    if (digit.evaluate().isEmpty) return null;
    return int.tryParse(
      byKey(
            WidgetHarness.ofType<Text>(),
            GridSortArrow.rankKey,
          ).widgetAs<Text>().data ??
          '',
    );
  }

  /// Where the sort key number is (`null` if none).
  Rect? get rankRect => keyed(GridSortArrow.rankKey).evaluate().isEmpty
      ? null
      : byKey(WidgetHarness.ofType<Text>(), GridSortArrow.rankKey).rect;
}
