import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `CreateButton`: «Створити (Ins)».
class CreateButtonHarness extends ButtonHarness {
  CreateButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CreateButtonHarness>(
    'кнопка «Створити»',
    _isCreate,
    CreateButtonHarness.new,
  );

  static bool _isCreate(Widget w) => w is CreateButton;
}
