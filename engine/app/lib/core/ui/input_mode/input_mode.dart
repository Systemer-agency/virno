/// Whether the user works with a finger or with a mouse and a keyboard: the
/// single place every component asks.
///
/// [InputModeScope] is at the root of the app (`OblikApp`) and follows pointer
/// presses (in a browser also the `pointerdown` of the page, `pointerType`): a
/// finger or a pen switches the app to [InputMode.touch], a mouse or a trackpad
/// switches it back to [InputMode.pointer]. A mouse that only moves changes
/// nothing. The layout takes a new mode once the press is over, not while the
/// finger is still down (see [InputModeScope.of]). What is new for touch is on
/// only in [InputMode.touch]: the desktop (mouse, keys) stays as it is.
library;

import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import 'input_mode_io.dart' if (dart.library.js_interop) 'input_mode_web.dart';

/// How the user works now.
enum InputMode {
  /// A mouse (or a trackpad) and a keyboard: the desktop of BAS/1С.
  pointer,

  /// A finger (or a pen): a phone, a tablet, a touch screen.
  touch;

  /// What a press of pointer [kind] indicates; `null` if it tells nothing (an
  /// unknown device keeps the mode). For a widget that handles its own
  /// `PointerDownEvent`, since the scope above learns of the press after the
  /// widget does.
  static InputMode? ofPointer(PointerDeviceKind kind) => switch (kind) {
    PointerDeviceKind.touch ||
    PointerDeviceKind.stylus ||
    PointerDeviceKind.invertedStylus => touch,
    PointerDeviceKind.mouse || PointerDeviceKind.trackpad => pointer,
    PointerDeviceKind.unknown => null,
  };

  /// The mode the app starts in, before the first press. In a browser it
  /// depends on whether the main pointer is coarse (the media query
  /// `(pointer: coarse)`: a phone, a tablet); in a native build it is a touch
  /// mode on Android and iOS and the pointer elsewhere. It also stands for the
  /// device's main pointer, whatever the last press was made with.
  static InputMode get initial => debugInitial ?? platformInputMode();

  /// The input mode a test uses instead of the real device's ([initial]).
  @visibleForTesting
  static InputMode? debugInitial;
}

/// Watches the presses of the page under the app
/// ([InputModeScope.platformPresses]): [onPress] gets the mode of a press, and
/// [onRelease] runs when one is lifted, with the mode and how long it was held
/// by the clock of the page. Returns the function that stops watching.
typedef PlatformPresses = void Function() Function({
  required void Function(InputMode mode) onPress,
  required void Function(InputMode mode, Duration held) onRelease,
});

/// Provides [InputModeScope.of] to the app below it and switches the mode on
/// pointer presses anywhere in it (dialogs and menus included).
///
/// A press indicates its mode immediately, and the layout takes it when the
/// press is over: when the app has seen the last pointer lifted, or [handOver]
/// after the press began, whichever comes first. In the touch mode button
/// labels drop their keys («Записати (Ctrl+S)» → «Записати»), and the buttons
/// after them move: if the layout changed at the press, the first touch after
/// the mouse would land beside its button. In a browser with semantics on this
/// would happen: the engine gives the app the press up to 200 ms after the page
/// sees it (`ClickDebouncer`), and the app would look for the place of the
/// finger in the new layout.
class InputModeScope extends StatefulWidget {
  const InputModeScope({super.key, required this.child});

  final Widget child;

  /// The current mode; the widget that asks is rebuilt when it changes. Without
  /// a scope above (a widget test of one component) it is the pointer.
  ///
  /// In a build it is the mode of the layout, which a press switches only once
  /// it is over, so nothing moves under the finger. In a callback (`onTap`,
  /// `onLongPress`, a `Listener` of a lift) it is already the mode of the press
  /// that called it, before the layout has it. A widget that handles its own
  /// `PointerDownEvent` learns of the press before the scope does and reads
  /// [InputMode.ofPointer] of the event.
  static InputMode of(BuildContext context) {
    final model = context
        .dependOnInheritedWidgetOfExactType<_InputModeData>()
        ?.notifier;
    if (model == null) return InputMode.pointer;
    final building =
        SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks;
    return building ? model.layout : model.now;
  }

  /// How long after a press begins its mode reaches the layout, if the app has
  /// not seen it lifted by then. Longer than the 200 ms the web engine may hold
  /// a press back with semantics on (and the app never sees the lift of a press
  /// it receives as the «pressed» action), and shorter than a long press
  /// (`kLongPressTimeout`, 500 ms), so the menu a held finger opens is already
  /// in the touch mode.
  static const handOver = Duration(milliseconds: 300);

  /// For a tap callback: whether the finger press that ends in it was held as
  /// long as a long press (`kLongPressTimeout`) by the clock of the events. A
  /// page busy with a frame (a dashboard loading) delivers such a press late,
  /// with the press and lift together, and gestures, which count time by
  /// timers, take it for a tap: a long press on an entry of the side menu would
  /// open the section. A tap that must not act after a long press asks this
  /// first. A mouse press never counts as long: a click held down is still a
  /// click.
  static bool heldLong(BuildContext context) =>
      context
          .getInheritedWidgetOfExactType<_InputModeData>()
          ?.notifier
          ?.heldLong ??
      false;

  /// Whether a press of a finger or a pen switches to [InputMode.touch]; always
  /// in the app. The widget tests turn it off (`test/flutter_test_config.dart`,
  /// `integration_test/support/ live_app.dart`) because every `WidgetTester`
  /// tap is a touch, and desktop tests tap too. A test of a finger presses with
  /// `Harness.touch()`, which turns it on for its gesture. The mouse always
  /// switches back, whatever this is set to.
  @visibleForTesting
  static bool fingersSwitchMode = true;

  /// What the page under the app sees of presses before the app does: in a
  /// browser its `pointerdown`, `pointerup` and `pointercancel`
  /// ([watchPlatformPresses] of `input_mode_web.dart`), in a native build
  /// nothing. A test of the order of events in a browser puts its own page here
  /// (`InputModePage` of `test/core/ui/input_mode/`).
  @visibleForTesting
  static PlatformPresses platformPresses = watchPlatformPresses;

  @override
  State<InputModeScope> createState() => _InputModeScopeState();
}

class _InputModeScopeState extends State<InputModeScope> {
  final _model = _InputModeModel(InputMode.initial);

  /// The pointers the app has seen go down and not yet up, with the time
  /// of their press.
  final _down = <int, Duration>{};

  /// The presses the page has seen begin and not yet end.
  int _pageDown = 0;

  /// Gives the mode of a press to the layout [InputModeScope.handOver] after
  /// the press began.
  Timer? _handOver;

  /// Stops watching the presses of the page ([InputModeScope.platformPresses]).
  late final void Function() _stopWatching;

  @override
  void initState() {
    super.initState();
    // In a browser this also watches the page's own presses: with semantics on,
    // the engine gives a quick touch of a button to the app as an action rather
    // than a press of a finger, or delivers the press only later.
    _stopWatching = InputModeScope.platformPresses(
      onPress: (mode) {
        _pageDown++;
        _model.heldLong = false;
        _press(mode);
      },
      // The app may still receive the press (the engine is holding it back), so
      // the layout waits for its lift or for the hand-over.
      onRelease: (mode, held) {
        _pageDown = _pageDown > 0 ? _pageDown - 1 : 0;
        _model.heldLong = _isLong(mode, held);
      },
    );
  }

  @override
  void dispose() {
    _stopWatching();
    _handOver?.cancel();
    _model.dispose();
    super.dispose();
  }

  static bool _isLong(InputMode? mode, Duration held) =>
      mode == InputMode.touch && held >= kLongPressTimeout;

  void _onPointerDown(PointerDownEvent event) {
    _down[event.pointer] = event.timeStamp;
    _model.heldLong = false;
    final mode = InputMode.ofPointer(event.kind);
    if (mode != null) _press(mode);
  }

  /// The root sees a lift before the gestures below take it (it is earlier in
  /// the path of the press than the arena), so the layout gets the mode now,
  /// and the tap it ends runs before the next frame is laid out.
  void _onPointerUp(PointerEvent event) {
    final at = _down.remove(event.pointer);
    if (at != null && event is PointerUpEvent) {
      _model.heldLong = _isLong(
        InputMode.ofPointer(event.kind),
        event.timeStamp - at,
      );
    }
    if (_down.isEmpty && _pageDown == 0) _apply();
  }

  void _press(InputMode mode) {
    if (mode == InputMode.touch && !InputModeScope.fingersSwitchMode) return;
    _model.press(mode);
    _handOver ??= Timer(InputModeScope.handOver, _apply);
  }

  void _apply() {
    _handOver?.cancel();
    _handOver = null;
    _model.apply();
  }

  @override
  Widget build(BuildContext context) => Listener(
    // Sees every press in the window and takes none of them.
    behavior: HitTestBehavior.translucent,
    onPointerDown: _onPointerDown,
    onPointerUp: _onPointerUp,
    onPointerCancel: _onPointerUp,
    child: _InputModeData(notifier: _model, child: widget.child),
  );
}

/// The layout's mode and the current press's mode.
class _InputModeModel extends ChangeNotifier {
  _InputModeModel(this._layout);

  InputMode _layout;
  InputMode? _press;

  /// [InputModeScope.heldLong]: the last press a finger lifted.
  bool heldLong = false;

  /// What the widgets are built in.
  InputMode get layout => _layout;

  /// What a callback is in: the press being handled, before the layout
  /// has it.
  InputMode get now => _press ?? _layout;

  void press(InputMode mode) => _press = mode;

  /// The press is over: the layout takes its mode.
  void apply() {
    final mode = _press;
    _press = null;
    if (mode == null || mode == _layout) return;
    _layout = mode;
    notifyListeners();
  }
}

class _InputModeData extends InheritedNotifier<_InputModeModel> {
  const _InputModeData({required super.notifier, required super.child});
}
