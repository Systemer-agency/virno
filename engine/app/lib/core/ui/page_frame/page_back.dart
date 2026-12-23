part of 'page_frame.dart';

/// Where the «Назад» of a page leads. The program works without a browser's
/// «Назад» button, which the window of an installed program and the desktop
/// build lack.
sealed class PageBackTarget {
  const PageBackTarget();
}

/// The page is on top of another page of its navigator, either pushed over the
/// list that opened it or over its parent route that go_router built under it
/// (`/documents/:id` over `/documents`), so «Назад» pops it.
final class PageBackPop extends PageBackTarget {
  const PageBackPop();
}

/// Nothing is under the page, but its route has a parent in the route tree
/// whose page is not built (a parent made by [PageBack.parentRoute]), so
/// «Назад» goes to [location].
final class PageBackUp extends PageBackTarget {
  const PageBackUp(this.location);

  final String location;
}

/// The «Назад» of pages: the shared rule for the «←» of [PageFrame], for Esc
/// and Alt+← of `PageBackKeys` and for the system «назад» (the Android
/// gesture). It is the same in a browser, in the window of an installed program
/// and in the desktop build (no condition on the platform or the display mode).
///
/// A page opened over another one goes back to it. A page opened directly (by
/// its address, Ctrl+K, a link or a reload) goes to its parent in the route
/// tree: nested `GoRoute`s build the parent page under it, so this is the same
/// pop, and a parent without its own page is [parentRoute]. A section of the
/// menu has neither, so it has no «←».
///
/// The way back asks about unsaved changes as every exit does: a pop and a `go`
/// both run the `onExit` of the route ([LeaveGuards]), and a page with its own
/// close (a form that reports the saved document, a report that first goes back
/// through its own drill-down) passes it as `PageFrame.onBack`.
abstract final class PageBack {
  /// The label and the tooltip of «←».
  static const label = 'Назад';

  /// Where «Назад» of the page of [context] leads; `null` means nowhere (a
  /// section of the menu, a frame in a dialog, no router).
  ///
  /// [context] is rebuilt when a page appears under its page or goes away
  /// (`ModalRoute.of`).
  static PageBackTarget? targetOf(BuildContext context) {
    final route = ModalRoute.of(context);
    if (route == null || route.settings is! Page<Object?>) return null;
    if (route.impliesAppBarDismissal) return const PageBackPop();
    final router = GoRouter.maybeOf(context);
    if (router == null) return null;
    final key = (route.settings as Page<Object?>).key;
    final parent = _parentOf(
      key,
      router.routerDelegate.currentConfiguration.matches,
      null,
    );
    return parent == null ? null : PageBackUp(parent);
  }

  /// Whether the page of [context] was opened over another one (`context.push`,
  /// `pushPage`) rather than built from its address: a form opened directly
  /// goes back to a parent it can name better than the bare route (a document
  /// goes back to the journal of its kind).
  static bool isPushed(BuildContext context) {
    final page = ModalRoute.of(context)?.settings;
    if (page is! Page<Object?>) return false;
    final router = GoRouter.maybeOf(context);
    if (router == null) return false;
    bool walk(List<RouteMatchBase> matches) {
      for (final m in matches) {
        switch (m) {
          case ImperativeRouteMatch() when m.pageKey == page.key:
            return true;
          case ShellRouteMatch():
            if (walk(m.matches)) return true;
          default:
        }
      }
      return false;
    }

    return walk(router.routerDelegate.currentConfiguration.matches);
  }

  /// Goes back from the page of [context] according to [targetOf]: pops it or
  /// goes to its parent, and does nothing if there is nowhere to go. The page's
  /// own close (`PageFrame.onBack`) is up to the caller.
  static Future<void> go(BuildContext context) {
    switch (targetOf(context)) {
      case PageBackPop():
        final route = ModalRoute.of(context);
        if (route != null && route.isCurrent) {
          return Navigator.of(context).maybePop();
        }
      case PageBackUp(:final location):
        GoRouter.of(context).go(location);
      case null:
    }
    return Future.value();
  }

  /// A parent in the route tree without its own page: the [routes] under [path]
  /// get a «←» to it when opened directly, and [path] itself goes to [to] (the
  /// address of a page that exists). It is for a page whose address does not
  /// lie under its parent's: a processor (`/processor/:section/:code`) is under
  /// its section `/section/:code`.
  ///
  /// The paths of [routes] and their page identifiers (`page:<route>`) stay
  /// unchanged.
  static GoRoute parentRoute({
    required String path,
    required String Function(GoRouterState state) to,
    required List<RouteBase> routes,
  }) => GoRoute(
    path: path,
    // A route-level redirect runs for every location under the route, so only
    // the parent itself redirects.
    redirect: (context, state) =>
        Uri.decodeFull(state.uri.path) == Uri.decodeFull(state.matchedLocation)
        ? to(state)
        : null,
    routes: routes,
  );

  /// The location of the nearest route above the match of the page [key]
  /// in [matches] (the shells are walked through, not counted).
  static String? _parentOf(
    LocalKey? key,
    List<RouteMatchBase> matches,
    String? above,
  ) {
    var parent = above;
    for (final m in matches) {
      switch (m) {
        case ImperativeRouteMatch():
          if (m.pageKey == key) return parent;
          final inner = _parentOf(key, m.matches.matches, parent);
          if (inner != null) return inner;
        case RouteMatch():
          if (m.pageKey == key) return parent;
          parent = m.matchedLocation;
        case ShellRouteMatch():
          final inner = _parentOf(key, m.matches, parent);
          if (inner != null) return inner;
        default:
      }
    }
    return null;
  }

  /// The way back of the page that holds the keyboard. That is the page whose
  /// frame has the primary focus or, when the focus is in the shell around the
  /// pages (the side menu, the top bar, nowhere), the current page of the
  /// router. `null` when a dialog or a menu has the focus, or the page has
  /// nowhere to go back to.
  static Future<void> Function()? ofKeyboard() {
    final page = _PageKeepsFocusState.holdingKeyboard();
    return page?._back;
  }
}
