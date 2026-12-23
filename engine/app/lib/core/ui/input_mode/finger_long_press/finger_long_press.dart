import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';

/// A long press of a finger or a pen on [child]: [onLongPressStart] gets the
/// position of the finger, to open the menu that a right click opens for the
/// mouse.
///
/// The only place a long press lives in the app (enforced by
/// `test/architecture/long_press_test.dart`):
/// - **the mouse never makes one.** The recognizer takes only the pointers of
///   [devices], so a mouse held down on a card of a table part is still a click
///   and expands it, and a slow click on a cell of the matrix or of a report
///   still selects or drills;
/// - **the first finger after the mouse makes one.** The recognizer is always
///   there, whatever mode the layout is in, so a touch laptop opens the menu
///   with its first long touch after the mouse; the callback need not check the
///   mode, since its press is a finger's;
/// - **no node in the semantics tree.** A screen reader, and the web with
///   semantics on, reach what the menu does with the right button and the keys;
///   an action on a node would add nothing (and a «tap» of a node drops the
///   press of a click).
///
/// A null [onLongPressStart] turns it off without changing the tree: the edited
/// cell of a table part gives its long press to its text field and keeps the
/// field's state.
///
/// It joins the gesture arena beside the taps at the same place: a finger held
/// as long as a long press takes the press from them, and a finger that moves
/// farther than a press allows gives it to the scroll.
///
/// Put it above whatever the mode switch rebuilds, first of all a mouse
/// `Tooltip` (`TooltipVisibility` off in the touch mode builds a different tree
/// under it). The first long touch after the mouse switches the layout at
/// `InputModeScope.handOver` (300 ms), before the long press (500 ms), so a
/// recognizer built anew at that point has lost the finger (a cell of a report
/// that drills). [debugCheckAboveModeTooltips] enforces this in a debug build
/// (every widget test): this widget and [FingerTap] fail under a `Tooltip` that
/// a `TooltipVisibility` above turns on and off.
class FingerLongPress extends StatelessWidget {
  const FingerLongPress({
    super.key,
    required this.onLongPressStart,
    this.behavior = HitTestBehavior.translucent,
    required this.child,
  });

  /// The pointers a long press is made by: a finger, a pen, its eraser.
  static const devices = {
    PointerDeviceKind.touch,
    PointerDeviceKind.stylus,
    PointerDeviceKind.invertedStylus,
  };

  final GestureLongPressStartCallback? onLongPressStart;

  /// How it takes hits; by default it does not block what is below it (it adds
  /// a gesture, not an area).
  final HitTestBehavior behavior;
  final Widget child;

  /// In a debug build, checks that [context], a gesture of a finger ([what]),
  /// is not under a `Tooltip` below a `TooltipVisibility`. A shown tooltip
  /// builds `RawTooltip` over its child, while a hidden one builds the child
  /// alone, so the mode switch rebuilds what is under it and a gesture there
  /// loses its press (the lock of «gestures above the tooltips»). Returns true,
  /// for an `assert`.
  static bool debugCheckAboveModeTooltips(BuildContext context, String what) {
    if (!kDebugMode) return true;
    Tooltip? tooltip;
    context.visitAncestorElements((e) {
      final w = e.widget;
      if (w is Tooltip) {
        tooltip ??= w;
      } else if (w is TooltipVisibility) {
        if (tooltip != null) {
          throw FlutterError.fromParts([
            ErrorSummary(
              '$what under a Tooltip that TooltipVisibility turns '
              'on and off.',
            ),
            ErrorDescription(
              'The switch of the input mode rebuilds the child of the '
              'tooltip «${tooltip!.message}», and the gesture loses the '
              'press under way (the first press after a change of the '
              'device).',
            ),
            ErrorHint(
              'Put the gesture above the Tooltip (a long press is a finger '
              'or a pen only).',
            ),
          ]);
        }
        return false;
      }
      return true;
    });
    return true;
  }

  @override
  Widget build(BuildContext context) {
    assert(debugCheckAboveModeTooltips(context, 'FingerLongPress'));
    return GestureDetector(
      behavior: behavior,
      supportedDevices: devices,
      excludeFromSemantics: true,
      onLongPressStart: onLongPressStart,
      child: child,
    );
  }
}
