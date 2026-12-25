import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/page_tools/page_tools.dart';

import '../../../harness_core/harness.dart';

/// `PageTools`: the page with the buttons of the shell on the line of its
/// title.
class PageToolsHarness extends Harness {
  PageToolsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PageToolsHarness>(
    'кнопки сторінки',
    _isTools,
    PageToolsHarness.new,
  );

  static bool _isTools(Widget w) => w is PageTools;

  /// Whether the buttons are here (a wide window), not on the bar.
  bool get isShown => widgetAs<PageTools>().shown;

  /// The row of the buttons.
  WidgetHarness get tools => byKey(WidgetHarness.kind, PageTools.toolsKey);

  /// The buttons, left to right.
  List<ButtonHarness> get buttons => tools.all(ButtonHarness.kind);

  /// The state of the page under the buttons: the same object as long as the
  /// page keeps its place in the tree.
  Element pageElement(Key key) => tester.element(inside(find.byKey(key)).first);
}
