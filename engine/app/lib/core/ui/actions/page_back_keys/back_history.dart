// The browser history for what is open over a page ([BackLayers]: the drawer
// «☰», a dialog, a module's side panel over the page). In a browser and in the
// window of an installed web app, the browser's «назад» (however it is pressed)
// walks the browser history, not the router's `popRoute`. A layer over the page
// that «назад» closes first needs its own entry there.
import 'package:flutter/widgets.dart';

import 'back_history_io.dart'
    if (dart.library.js_interop) 'back_history_web.dart'
    as platform;

/// The browser history entries that layers over a page add and remove.
abstract class BackHistory {
  const BackHistory();

  /// This platform's history: the browser's on the web, none elsewhere (there
  /// «назад» is `popRoute`, `ChildBackButtonDispatcher`).
  static BackHistory current = platform.backHistory;

  /// Whether «назад» walks the history of a browser here.
  bool get browser;

  /// Adds a browser entry with [entry] (the address and state of the page under
  /// the layer), so «назад» from it shows the same page.
  void push(RouteInformation entry);

  /// Moves the browser one entry back (the layer was closed another way).
  void back();
}
