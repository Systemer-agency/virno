import 'package:web/web.dart' as web;

import 'entry_browser.dart';

/// Web: the session storage and the address of the tab
/// (`entry_browser.dart`).
class PageEntryBrowser implements EntryBrowser {
  const PageEntryBrowser();

  @override
  String? take(String key) {
    try {
      final storage = web.window.sessionStorage;
      final value = storage.getItem(key);
      storage.removeItem(key);
      return value;
    } on Object {
      // A browser that keeps nothing for the page: the entry page opens again.
      return null;
    }
  }

  @override
  void open(String address) => web.window.location.assign(address);
}
