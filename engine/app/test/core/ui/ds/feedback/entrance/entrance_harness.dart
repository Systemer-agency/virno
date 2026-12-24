import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsEntrance`: a block of a page coming in with the page.
class DsEntranceHarness extends Harness {
  DsEntranceHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsEntranceHarness>(
    'поява блоку',
    _isEntrance,
    DsEntranceHarness.new,
  );

  static bool _isEntrance(Widget w) => w is DsEntrance;

  DsEntranceState get _state => stateAs<DsEntranceState>();

  /// The place of the block among those that come in together.
  int get order => widgetAs<DsEntrance>().order;

  /// How far the block has come, 0…1.
  double get progress => _state.progress;

  /// Whether the block is still on its way.
  bool get isMoving => _state.isMoving;

  /// How visible the block is now, 0…1.
  double get opacity => first(DsFadeHarness.kind).opacity;

  /// How far below its place the block is drawn now.
  double get rise {
    final own = inside(find.byType(Transform)).evaluate().first;
    return (own.widget as Transform).transform.getTranslation().y;
  }
}
