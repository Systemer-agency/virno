import 'entry_browser.dart';

/// Desktop and tests: no browser page (`entry_browser.dart`).
class PageEntryBrowser implements EntryBrowser {
  const PageEntryBrowser();

  @override
  String? take(String key) => null;

  @override
  void open(String address) {}
}
