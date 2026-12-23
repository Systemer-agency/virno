import 'page_exit.dart';

/// Desktop: no page to leave (`page_exit.dart`).
class BrowserPageExit implements PageExitSource {
  const BrowserPageExit();

  @override
  void Function() watch({
    required void Function() onExit,
    required void Function() onReturn,
  }) => () {};
}

/// Desktop: no request needs to outlive a page, so nothing is sent
/// (`page_exit.dart`).
void postOnExit(Uri endpoint, Map<String, String> headers, String body) {}
