import 'dart:async';

import 'package:flutter/gestures.dart' show kLongPressTimeout, kTouchSlop;
import 'package:flutter/widgets.dart';

import '../finger_long_press/finger_long_press.dart';
import '../input_mode.dart';

/// A tap of a finger on [child]: calls [onTap] when a pointer goes down and up
/// again without moving farther than a tap may, in less time than a long press,
/// while the app is in the touch mode (`InputModeScope` at the lift; in a test
/// only a finger of `Harness.touch()`).
///
/// It listens outside the gesture arena, so the double click of the mouse, the
/// scroll of a grid and the buttons inside keep their gestures, and the lift
/// acts immediately, without waiting for a double tap. It adds no node to the
/// semantics tree (no «tap» action): in a browser with semantics on, a quick
/// touch still reaches it as a finger, not as a button action. It wraps a grid
/// cell that a finger edits with one tap and a mouse with a double click (the
/// table part, the matrix).
class FingerTap extends StatefulWidget {
  const FingerTap({super.key, required this.onTap, required this.child});

  final VoidCallback onTap;
  final Widget child;

  @override
  State<FingerTap> createState() => _FingerTapState();
}

class _FingerTapState extends State<FingerTap> {
  int? _pointer;
  Offset _down = Offset.zero;

  /// A press held as long as a long press is not a tap any more.
  Timer? _held;

  void _onDown(PointerDownEvent e) {
    _pointer = e.pointer;
    _down = e.position;
    _held?.cancel();
    _held = Timer(kLongPressTimeout, _forget);
  }

  void _forget() {
    _pointer = null;
    _held?.cancel();
    _held = null;
  }

  @override
  void dispose() {
    _held?.cancel();
    super.dispose();
  }

  void _onMove(PointerMoveEvent e) {
    if (e.pointer == _pointer && (e.position - _down).distance > kTouchSlop) {
      _forget(); // a scroll, not a tap
    }
  }

  void _onUp(PointerUpEvent e) {
    if (e.pointer != _pointer) return;
    _forget();
    if (InputModeScope.of(context) != InputMode.touch) return;
    widget.onTap();
  }

  @override
  Widget build(BuildContext context) {
    // Above the tooltips of the mouse, as a long press.
    assert(FingerLongPress.debugCheckAboveModeTooltips(context, 'FingerTap'));
    return Listener(
      behavior: HitTestBehavior.opaque,
      onPointerDown: _onDown,
      onPointerMove: _onMove,
      onPointerUp: _onUp,
      onPointerCancel: (_) => _forget(),
      child: widget.child,
    );
  }
}
