import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/core.dart';

/// `DuoIcon`: the icon of a place, its light under its line.
class DuoIconHarness extends Harness {
  DuoIconHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DuoIconHarness>(
    'двоколірний значок',
    _isDuo,
    DuoIconHarness.new,
  );

  static bool _isDuo(Widget w) => w is DuoIcon;

  /// The drawn layers, the lowest first: the light and the line, or the line
  /// alone.
  List<Icon> get layers => [
    for (final e in inside(find.byType(Icon)).evaluate()) e.widget as Icon,
  ];

  Icon get line => layers.last;

  /// The light; `null` for an icon without one.
  Icon? get light => layers.length > 1 ? layers.first : null;
}
