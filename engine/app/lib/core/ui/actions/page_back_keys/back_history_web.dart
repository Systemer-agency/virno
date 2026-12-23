import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

import 'back_history.dart';

/// The browser: an entry of the history while a layer is over the page.
const BackHistory backHistory = _BrowserHistory();

class _BrowserHistory extends BackHistory {
  const _BrowserHistory();

  @override
  bool get browser => true;

  /// Uses the same router address and state as the entry under it, so «Вперед»
  /// back to it shows the same page.
  @override
  void push(RouteInformation entry) => SystemNavigator.routeInformationUpdated(
    uri: entry.uri,
    state: entry.state,
  );

  @override
  void back() => web.window.history.back();
}
