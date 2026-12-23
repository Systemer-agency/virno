import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `RowCardMotion`: how much of the card is present, whether it is
/// moving, and the height it takes now.
class RowCardMotionHarness extends Harness {
  RowCardMotionHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RowCardMotionHarness>(
    'рух картки рядка',
    _isMotion,
    RowCardMotionHarness.new,
  );

  static bool _isMotion(Widget w) => w is RowCardMotion;

  RowCardMotionState get _state => stateAs<RowCardMotionState>();

  /// 0 means none of the card is there, 1 all of it.
  double get presence => _state.presence;

  /// Whether the card is appearing or disappearing now.
  bool get isMoving => _state.isMoving;

  /// The height the card takes now.
  double get height => size.height;
}
