import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `GenerateButton`: «Сформувати (Ctrl+Enter)» with a spinner while busy.
class GenerateButtonHarness extends ButtonHarness {
  GenerateButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GenerateButtonHarness>(
    'кнопка «Сформувати»',
    _isGenerate,
    GenerateButtonHarness.new,
  );

  static bool _isGenerate(Widget w) => w is GenerateButton;
}
