import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'back_layers.dart';

/// The popup menus that are routes of a navigator (`showMenu`,
/// `PopupMenuButton`, such as the «⋮» of pages, forms, reports and a module's
/// panel, and the list of a `DropdownButton`), treated as «назад» layers
/// ([BackLayers]). The browser's «Назад», however pressed, closes the open menu
/// first, not the layer under it (a module's panel, a list) and not the page; a
/// menu closed by a choice or Esc removes its entry, as a dialog does. The same
/// rule at every width.
///
/// One place covers them all: the observer of a navigator sees every popup
/// route pushed on it, whoever pushed it. The router puts one on the navigator
/// of the program and one on the navigator of the pages (`createRouter`), and a
/// menu goes on the nearest one. The dialogs of the seam (`RawDialogRoute`:
/// `showAppDialog`, `showAppCard`) register themselves (`app_dialog.dart`) and
/// are left alone here.
///
/// It applies in a build with its own window too: there the system «назад»
/// (`popRoute`) closes the top layer before the page (`PageBackKeys`), so a
/// menu must be that top layer, or «назад» would close the drawer «☰» or the
/// panel under it. A layer adds no history entry there.
class MenuRouteLayers extends NavigatorObserver {
  final _layers = <Route<Object?>, BackLayer>{};

  /// The menus on their way out: an entry is chosen, the menu still fades.
  static final _leaving = <Future<Object?>>{};

  /// Completes when no menu is on the screen any more, also one that still
  /// fades out; at once if there is none.
  static Future<void> get gone => Future.wait(_leaving);

  static bool _isMenu(Route<Object?> route) =>
      route is PopupRoute && route is! RawDialogRoute;

  @override
  void didPush(Route<Object?> route, Route<Object?>? previousRoute) {
    if (!_isMenu(route)) return;
    _layers[route] = BackLayers.open(
      route: true,
      onBack: () {
        final navigator = route.navigator;
        if (navigator == null || !route.isActive) return;
        if (route.isCurrent) {
          navigator.pop();
        } else {
          navigator.removeRoute(route);
        }
      },
    );
  }

  @override
  void didPop(Route<Object?> route, Route<Object?>? previousRoute) =>
      _gone(route);

  @override
  void didRemove(Route<Object?> route, Route<Object?>? previousRoute) =>
      _gone(route);

  @override
  void didReplace({Route<Object?>? newRoute, Route<Object?>? oldRoute}) {
    if (oldRoute != null) _gone(oldRoute);
  }

  void _gone(Route<Object?> route) {
    _layers.remove(route)?.close();
    if (!_isMenu(route)) return;
    final left = (route as PopupRoute<Object?>).completed;
    _leaving.add(left);
    unawaited(left.whenComplete(() => _leaving.remove(left)));
  }
}
