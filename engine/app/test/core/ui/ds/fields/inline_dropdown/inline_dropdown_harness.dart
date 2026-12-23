import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsInlineDropdown`: a list inside a grid row.
class DsInlineDropdownHarness extends Harness {
  DsInlineDropdownHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsInlineDropdownHarness>(
    'список у рядку',
    _isInline,
    DsInlineDropdownHarness.new,
  );

  static bool _isInline(Widget w) => w is DsInlineDropdown;

  @override
  bool get isEnabled {
    if (!exists) return false;
    return widgetAs<DsInlineDropdown<Object?>>().isEnabled;
  }
}
