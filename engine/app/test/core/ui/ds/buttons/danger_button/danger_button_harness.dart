import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DangerButton` (filled, `.outlined`, `.text`): the colours of an error.
class DangerButtonHarness extends ButtonHarness {
  DangerButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DangerButtonHarness>(
    'небезпечна кнопка',
    _isDanger,
    DangerButtonHarness.new,
  );

  static bool _isDanger(Widget w) => w is DangerButton;

  DsButtonKind get buttonKind => widgetAs<DangerButton>().kind;
}
