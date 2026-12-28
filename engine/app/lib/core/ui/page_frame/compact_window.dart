import 'package:material_ui/material_ui.dart';

import '../ds/ds.dart';

/// A phone window: narrower than [DsBreakpoint.phone] (held upright) or lower
/// than [DsBreakpoint.compactHeight] (held landscape), see
/// [DsBreakpoint.isCompactWindow]. The shell then hides its side menu under «☰»
/// and a title bar keeps one line of buttons (`ActionFold`), so the height goes
/// to the rows.
abstract final class CompactWindow {
  static bool isCompact(Size window) => DsBreakpoint.isCompactWindow(window);

  /// Whether the window of [context] is a phone's; the caller is rebuilt
  /// when the window size changes.
  static bool of(BuildContext context) => isCompact(MediaQuery.sizeOf(context));

  /// Whether the window of [context] is low and not a phone's
  /// ([DsBreakpoint.isLowWindow]).
  static bool lowOf(BuildContext context) =>
      DsBreakpoint.isLowWindow(MediaQuery.sizeOf(context));
}
