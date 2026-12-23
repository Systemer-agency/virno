import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `DsChangedMark`, the steady «changed here, not saved yet» mark over a
/// field.
class DsChangedMarkHarness extends Harness {
  DsChangedMarkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsChangedMarkHarness>(
    'позначка зміни',
    _isMark,
    DsChangedMarkHarness.new,
  );

  static bool _isMark(Widget w) => w is DsChangedMark;

  /// Whether the field is marked (the mark may still be coming or going).
  bool get isMarked => widgetAs<DsChangedMark>().marked;

  /// How strongly the mark is drawn now, 0…1.
  double get strength => stateAs<DsChangedMarkState>().strength;
}
