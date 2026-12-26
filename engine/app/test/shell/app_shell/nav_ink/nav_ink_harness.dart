// Harness of `NavInk`: a press area of the side menu and its focus ring.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/nav_ink/nav_ink.dart';

import '../../../harness_core/harness.dart';

class NavInkHarness extends Harness {
  NavInkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NavInkHarness>(
    'пункт бокового меню',
    _isInk,
    NavInkHarness.new,
  );

  static bool _isInk(Widget w) => w is NavInk;

  /// The key of the entry (`nav-<code>`).
  Key get inkKey => widgetAs<NavInk>().inkKey;

  /// The colour of the ring of the keyboard focus; `null` without it.
  Color? get ring {
    for (final e in descendantsOf(element)) {
      if (e.widget case DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(:final border),
      )) {
        return border?.top.color;
      }
    }
    return null;
  }
}
