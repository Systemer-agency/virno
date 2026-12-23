import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsGridCellButton`: the calendar or picker button at the right edge of
/// the current cell of an editable grid.
class DsGridCellButtonHarness extends ButtonHarness {
  DsGridCellButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsGridCellButtonHarness>(
    'кнопка клітинки',
    _isCellButton,
    DsGridCellButtonHarness.new,
  );

  static bool _isCellButton(Widget w) => w is DsGridCellButton;

  /// The icon it shows.
  IconData get icon => widgetAs<DsGridCellButton>().icon;

  /// Whether the button stays out of the keyboard focus order (F4 opens
  /// the same).
  bool get excludedFromFocus =>
      first(WidgetHarness.ofType<ExcludeFocus>())
          .widgetAs<ExcludeFocus>()
          .excluding;
}
