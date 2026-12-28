import 'package:flutter/widgets.dart';

import '../../../core/ui/page_frame/compact_window.dart';
import '../../../shell/app_shell/shell_dock_area/shell_dock_area.dart';

/// The person goes from the window of the helper to a screen: on a phone, where
/// it lies over the page, it goes away.
void leaveHelper(BuildContext context) {
  if (CompactWindow.of(context)) ShellDockArea.close(context);
}
