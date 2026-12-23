/// The web client's page goes away (the tab or browser is closed, the page
/// reloads or goes to another address) or comes back from the browser's
/// back-forward cache. The window tells the server it has nothing open any more
/// (`presence.set {}`), so others' «Також відкрито» does not name a closed
/// browser; the server forgets a window that went away without a word after
/// `presence::TTL_SECS`.
///
/// The desktop build has no page: nothing is watched there, and the process
/// ends with the window.
library;

export 'page_exit_io.dart' if (dart.library.js_interop) 'page_exit_web.dart';

/// Watches the page ([watchPageExit] by default; tests supply their own).
abstract interface class PageExitSource {
  /// [onExit] is called when the page goes away, [onReturn] when it is shown
  /// again from the browser cache. The returned function stops watching.
  void Function() watch({
    required void Function() onExit,
    required void Function() onReturn,
  });
}
