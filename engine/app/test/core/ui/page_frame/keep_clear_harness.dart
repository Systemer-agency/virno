import 'package:flutter/widgets.dart';
import 'package:oblik/core/ui/page_frame/keep_clear.dart';

import '../../../harness_core/core.dart';

/// `KeepClear`: a part of a page that must stay in sight.
class KeepClearHarness extends Harness {
  KeepClearHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<KeepClearHarness>(
    'завжди на видноті',
    _isKept,
    KeepClearHarness.new,
  );

  static bool _isKept(Widget w) => w is KeepClear;
}
