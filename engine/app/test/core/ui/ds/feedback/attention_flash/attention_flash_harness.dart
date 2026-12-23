import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsAttentionFlash`: the short flash over a place a form leads to.
class DsAttentionFlashHarness extends Harness {
  DsAttentionFlashHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsAttentionFlashHarness>(
    'спалах уваги',
    _isFlash,
    DsAttentionFlashHarness.new,
  );

  static bool _isFlash(Widget w) => w is DsAttentionFlash;

  /// The number of flashes requested.
  int get pulse => widgetAs<DsAttentionFlash>().pulse;

  /// How strong the flash is now, 0…1.
  double get strength => stateAs<DsAttentionFlashState>().strength;

  /// Whether the flash is drawn now.
  bool get isLit => strength > 0;
}
