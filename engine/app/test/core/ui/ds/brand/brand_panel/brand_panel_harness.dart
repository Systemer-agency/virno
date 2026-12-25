import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `BrandPanel`: the program's own side of the login window.
class BrandPanelHarness extends Harness {
  BrandPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BrandPanelHarness>(
    'панель програми',
    _isPanel,
    BrandPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is BrandPanel;

  String get title => widgetAs<BrandPanel>().title;

  /// The words of the points, top to bottom.
  List<String> get points => widgetAs<BrandPanel>().points;

  /// The colour of the band.
  Color get ground =>
      tester.widget<ColoredBox>(inside(find.byType(ColoredBox)).first).color;

  /// The large check mark that is written once.
  CheckMarkHarness get mark => first(CheckMarkHarness.kind);

  /// The text showing [value].
  WidgetHarness textOf(String value) => child(
    WidgetHarness.kind,
    firstOf(inside(find.text(value))),
    'текст «$value»',
  );
}
