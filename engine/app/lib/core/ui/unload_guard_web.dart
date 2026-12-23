import 'dart:js_interop';

import 'package:web/web.dart' as web;

/// Web: while armed, a `beforeunload` listener makes the browser ask
/// «Залишити сайт? Внесені зміни може бути не збережено» (the text is the
/// browser's own, a page cannot set it).
class UnloadGuard {
  JSFunction? _listener;

  /// Whether the guard is armed.
  bool get active => _listener != null;

  /// Arms ([value] `true`) or disarms the guard.
  set active(bool value) {
    if (value == active) return;
    if (value) {
      final listener = _onBeforeUnload.toJS;
      _listener = listener;
      web.window.addEventListener('beforeunload', listener);
    } else {
      web.window.removeEventListener('beforeunload', _listener);
      _listener = null;
    }
  }

  static void _onBeforeUnload(web.Event event) {
    event.preventDefault();
    if (event.isA<web.BeforeUnloadEvent>()) {
      (event as web.BeforeUnloadEvent).returnValue = '';
    }
  }

  void dispose() => active = false;
}
