import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `InkCell`: a part of a sheet that opens something.
class InkCellHarness extends Harness {
  InkCellHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<InkCellHarness>(
    'клітинка аркуша',
    _isCell,
    InkCellHarness.new,
  );

  static bool _isCell(Widget w) => w is InkCell;

  /// The line inside its edge while the keyboard is on it; `null` without.
  BorderSide? get focusLine {
    final box = tester.widget<DecoratedBox>(
      inside(find.byType(DecoratedBox)).first,
    );
    return ((box.decoration as BoxDecoration).border as Border?)?.top;
  }
}
