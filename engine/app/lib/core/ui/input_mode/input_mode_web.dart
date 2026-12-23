import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'input_mode.dart';

/// Web: touch mode if the main pointer of the device is coarse
/// (`(pointer: coarse)`: a finger on a phone or tablet); a mouse or a trackpad
/// is a fine pointer.
InputMode platformInputMode() =>
    web.window.matchMedia('(pointer: coarse)').matches
    ? InputMode.touch
    : InputMode.pointer;

/// Web ([PlatformPresses]): reports every `pointerdown` of the page, by its
/// `pointerType`, before the engine takes it, and every `pointerup` and
/// `pointercancel`, with how long the press was held. With the semantics tree
/// on (a screen reader, the test driver) the engine keeps a quick touch of a
/// button for 200 ms and gives the app the «pressed» action, not the finger
/// (`ClickDebouncer`), so the root `Listener` never sees that press, or sees it
/// only after the page has. Returns the function that stops watching.
void Function() watchPlatformPresses({
  required void Function(InputMode mode) onPress,
  required void Function(InputMode mode, Duration held) onRelease,
}) {
  InputMode? modeOf(web.Event event) => !event.isA<web.PointerEvent>()
      ? null
      : switch ((event as web.PointerEvent).pointerType) {
          'touch' || 'pen' => InputMode.touch,
          'mouse' => InputMode.pointer,
          _ => null,
        };

  // Each pointer's press time, by the clock of the page.
  final pressed = <int, double>{};

  void down(web.Event event) {
    final mode = modeOf(event);
    if (mode == null) return;
    pressed[(event as web.PointerEvent).pointerId] = event.timeStamp;
    onPress(mode);
  }

  void up(web.Event event) {
    final mode = modeOf(event);
    if (mode == null) return;
    final at = pressed.remove((event as web.PointerEvent).pointerId);
    final held = at == null || event.type != 'pointerup'
        ? Duration.zero
        : Duration(microseconds: ((event.timeStamp - at) * 1000).round());
    onRelease(mode, held);
  }

  final onDown = down.toJS;
  final onUp = up.toJS;
  final options = web.AddEventListenerOptions(capture: true, passive: true);
  web.window.addEventListener('pointerdown', onDown, options);
  web.window.addEventListener('pointerup', onUp, options);
  web.window.addEventListener('pointercancel', onUp, options);
  return () {
    final capture = web.EventListenerOptions(capture: true);
    web.window.removeEventListener('pointerdown', onDown, capture);
    web.window.removeEventListener('pointerup', onUp, capture);
    web.window.removeEventListener('pointercancel', onUp, capture);
  };
}
