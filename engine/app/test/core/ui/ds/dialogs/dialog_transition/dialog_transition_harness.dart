import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `DialogTransition`: how far a dialog has come in or left on its
/// route, that is its opacity, its scale and how far it is slid down.
class DialogTransitionHarness extends Harness {
  DialogTransitionHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DialogTransitionHarness>(
    'рух діалогу',
    _isTransition,
    DialogTransitionHarness.new,
  );

  static bool _isTransition(Widget w) => w is DialogTransition;

  /// A window (`pop`) or a page of a phone and a bottom sheet (`sheet`).
  DialogMotionKind get motion => widgetAs<DialogTransition>().kind;

  /// Where the window grows from.
  Alignment get origin => widgetAs<DialogTransition>().origin;

  W _first<W extends Widget>() {
    for (final d in descendantsOf(element)) {
      if (d.widget is W) return d.widget as W;
    }
    throw HarnessFailure('$description: немає $W.');
  }

  /// 0 is invisible, 1 is fully visible.
  double get opacity => _first<FadeTransition>().opacity.value;

  /// [DsMotion.dialogScale] when a window starts moving, 1 once it is in place.
  double get scale => _first<ScaleTransition>().scale.value;

  /// How far down the dialog is slid, as a share of its own height: 1 is below
  /// the bottom edge, 0 is in place.
  double get slide => _first<SlideTransition>().position.value.dy;

  /// Whether nothing moves: the dialog is in place and fully visible.
  bool get atRest => opacity == 1 && scale == 1 && slide == 0;
}
