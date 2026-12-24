import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `DsEnter`, a block of a page that comes in when it is first shown.
class DsEnterHarness extends Harness {
  DsEnterHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsEnterHarness>(
    'блок, що з’являється',
    _isEnter,
    DsEnterHarness.new,
  );

  static bool _isEnter(Widget w) => w is DsEnter;

  /// The place of the block on its page.
  int get index => widgetAs<DsEnter>().index;

  /// How far the block is in, 0…1.
  double get presence => stateAs<DsEnterState>().presence;

  /// Whether it is coming in now.
  bool get isMoving => stateAs<DsEnterState>().isMoving;

  /// How far below its place the content is drawn now.
  double get rise {
    final content = tester.renderObject<RenderBox>(
      inside(find.byWidget(widgetAs<DsEnter>().child)),
    );
    return content.localToGlobal(Offset.zero).dy - rect.top;
  }

  /// Whether it draws through its own layer now.
  bool get isComposited => first(DsFadeHarness.kind).isComposited;
}
