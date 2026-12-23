import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `DsAppear`, a banner that appears and disappears in place.
class DsAppearHarness extends Harness {
  DsAppearHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsAppearHarness>(
    'поява банера',
    _isAppear,
    DsAppearHarness.new,
  );

  static bool _isAppear(Widget w) => w is DsAppear;

  /// How far the child is in, 0…1.
  double get presence => stateAs<DsAppearState>().presence;

  /// Whether it is appearing or disappearing now.
  bool get isMoving => stateAs<DsAppearState>().isMoving;

  /// The height it takes now.
  double get height => size.height;

  /// Whether its child takes taps (not while it goes away).
  bool get takesTaps {
    // The outermost one under the root is the component's own, around the
    // child.
    final own = inside(find.byType(IgnorePointer)).evaluate().firstOrNull;
    return own == null || !(own.widget as IgnorePointer).ignoring;
  }
}

/// `DsBannerStack`: the strips over a form, coming and going.
class DsBannerStackHarness extends Harness {
  DsBannerStackHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsBannerStackHarness>(
    'смуги над формою',
    _isStack,
    DsBannerStackHarness.new,
  );

  static bool _isStack(Widget w) => w is DsBannerStack;

  /// The keys of the strips drawn now, including those going away.
  List<Object> get stripKeys => stateAs<DsBannerStackState>().keys;

  /// The strips, top to bottom.
  List<DsAppearHarness> get strips => all(DsAppearHarness.kind);

  /// The height of the strips now.
  double get height => size.height;
}

/// `DsFade`: a thing at the opacity of its animation.
class DsFadeHarness extends Harness {
  DsFadeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsFadeHarness>(
    'прояв',
    _isFade,
    DsFadeHarness.new,
  );

  static bool _isFade(Widget w) => w is DsFade;

  /// The opacity now.
  double get opacity => widgetAs<DsFade>().opacity.value;

  /// Whether it currently draws through its own layer (only while it fades).
  bool get isComposited =>
      (element.renderObject! as RenderDsFade).alwaysNeedsCompositing;
}
