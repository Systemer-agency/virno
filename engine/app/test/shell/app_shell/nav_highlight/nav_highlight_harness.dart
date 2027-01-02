// Harness of `NavHighlight`: the mark under the entries of the side menu, where
// it is painted now and where it belongs.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/nav_highlight/nav_highlight.dart';

import '../../../harness_core/harness.dart';

class NavHighlightHarness extends Harness {
  NavHighlightHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NavHighlightHarness>(
    'підсвітка меню',
    _isHighlight,
    NavHighlightHarness.new,
  );

  static bool _isHighlight(Widget w) => w is NavHighlight;

  RenderNavColumn get _column => element.renderObject! as RenderNavColumn;

  /// Whether the mark is on its way to the selected entry.
  bool get isMoving => tester.state<NavHighlightState>(root).isMoving;

  /// The mark as painted, on the screen; `null` when there is none.
  Rect? get drawnRect => switch (_column.drawnRect) {
    final rect? => rect.shift(_column.localToGlobal(Offset.zero)),
    null => null,
  };

  /// The colour of the mark; `null` when no section is open.
  Color? get fill => widgetAs<NavHighlight>().mark?.fill;

  /// Where the mark of the entry [index] belongs, on the screen.
  Rect rectOf(int index) =>
      _column.markRectOf(index)!.shift(_column.localToGlobal(Offset.zero));
}
