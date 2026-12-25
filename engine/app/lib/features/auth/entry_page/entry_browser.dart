/// What the entry page of a server needs of the browser (`entry_page.dart`).
library;

export 'entry_browser_io.dart'
    if (dart.library.js_interop) 'entry_browser_web.dart';

abstract interface class EntryBrowser {
  /// The value the entry page left under [key] in the session storage of this
  /// tab, removed from there; `null` if there is none.
  String? take(String key);

  /// Opens the page [address] of this server in place of the client.
  void open(String address);
}
