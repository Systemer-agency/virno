/// Keeps bug report data across page reloads. The ring of calls and the running
/// calls live in page memory, so reloading a browser tab would otherwise lose
/// exactly the moment the accountant is reporting. The web client stores them
/// in the tab's `sessionStorage` (deleted with the tab and never sent anywhere
/// except in a report the user sends); the desktop client has no page to reload
/// and stores nothing.
library;

import '../json.dart';

export 'diagnostics_store_io.dart'
    if (dart.library.js_interop) 'diagnostics_store_web.dart';

/// A store for the window's diagnostics that survives a reload.
abstract interface class DiagnosticsStore {
  /// What the tab's previous page left, or `null`.
  String? read();

  /// Keeps [text] for the next page of the tab.
  void write(String text);

  /// Calls [flush] when the page goes away (a reload, a closed tab).
  void onLeave(void Function() flush);
}

/// How long the page took to load: the browser's navigation timing and the
/// client's first frame, in milliseconds since navigation start; `null` outside
/// a browser.
typedef LoadTiming = JsonMap;
