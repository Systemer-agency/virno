// Harness for the «☰» drawer of a phone (`ShellDrawer`): where its panel is,
// whether it moves, the scrim and the focus inside it. A swipe is
// `panel.touchAndDrag`, and `swipeFrames` gives its frames after the finger
// lifts.
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:oblik/shell/app_shell/shell_drawer/shell_drawer.dart';

import '../../../harness_core/harness.dart';

class ShellDrawerHarness extends Harness {
  ShellDrawerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ShellDrawerHarness>(
    'шухляда «☰»',
    _isDrawer,
    ShellDrawerHarness.new,
  );

  static bool _isDrawer(Widget w) => w is ShellDrawer;

  ShellDrawerState get _state => stateAs<ShellDrawerState>();

  /// Whether it is open or opening.
  bool get isOpen => _state.isOpen;

  /// Whether it is moving now.
  bool get isMoving => _state.isMoving;

  /// How far the panel is in, 0…1, as drawn.
  double get position => _state.position;

  /// The panel with the menu (`nav-drawer`); absent while closed.
  WidgetHarness get panel => byKey(WidgetHarness.kind, const Key('nav-drawer'));

  /// The scrim over the page (`nav-drawer-scrim`).
  WidgetHarness get scrim =>
      byKey(WidgetHarness.kind, const Key('nav-drawer-scrim'));

  /// Whether the keyboard is inside the panel.
  bool get menuHasFocus {
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null || !panel.exists) return false;
    var inside = false;
    focus.context?.visitAncestorElements((a) {
      if (a.widget.key == const Key('nav-drawer')) {
        inside = true;
        return false;
      }
      return true;
    });
    return inside;
  }

  /// A finger drags the panel [by] slowly (no fling) and lets it go. Returns
  /// where the panel is drawn just before the finger lifts, then in every frame
  /// after that until it rests: the motion after a swipe continues from where
  /// the finger left it.
  Future<List<double>> swipeFrames(Offset by) async {
    final frames = <double>[];
    await HarnessFinger.press(() async {
      final finger = await tester.startGesture(
        panel.center,
        kind: PointerDeviceKind.touch,
      );
      await tester.pump(const Duration(milliseconds: 50));
      for (var i = 1; i <= 10; i++) {
        await finger.moveBy(by / 10);
        await tester.pump(const Duration(milliseconds: 50));
      }
      // The finger rests: the speed at lifting is none.
      await tester.pump(const Duration(milliseconds: 300));
      frames.add(position);
      await finger.up();
    });
    const frame = Duration(milliseconds: 16);
    for (var i = 0; i < 40; i++) {
      await tester.pump(frame);
      frames.add(position);
      if (!isMoving) break;
    }
    await settle();
    return frames;
  }

  /// A finger drags from the left edge of the window to the right, the gesture
  /// that opens a side menu in other programs. The shell has none: in phone
  /// browsers the edge means «Назад».
  Future<void> swipeFromLeftEdge() async {
    final window = tester.view.physicalSize / tester.view.devicePixelRatio;
    await HarnessFinger.press(() async {
      await tester.dragFrom(
        Offset(2, window.height / 2),
        const Offset(250, 0),
        kind: PointerDeviceKind.touch,
      );
    });
    await settle();
  }

  /// A tap on the scrim at the right of the panel.
  Future<void> tapScrim() async {
    final window = tester.view.physicalSize / tester.view.devicePixelRatio;
    await tester.tapAt(Offset(window.width - 16, window.height / 2));
    await settle();
  }
}

/// The shell drawer on any harness.
extension ShellDrawerLookup on Harness {
  ShellDrawerHarness get drawer => screen.first(ShellDrawerHarness.kind);
}
