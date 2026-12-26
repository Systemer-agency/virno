/// Asks the browser to confirm leaving the page (reload, closing the tab,
/// typing another address) while a form has unsaved changes.
///
/// On the desktop build there is no page to leave: [UnloadGuard] does
/// nothing there.
///
/// [LeaveGuards] is the in-app counterpart: the side menu, Ctrl+K and
/// Alt+digit replace the whole route stack with `context.go`, so the form's
/// `PopScope` never runs; the routes of forms ask through `GoRoute.onExit`.
library;

import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:go_router/go_router.dart';

export 'unload_guard_io.dart'
    if (dart.library.js_interop) 'unload_guard_web.dart';

/// Whether the form may go away: `true` when there is nothing to keep, the
/// changes were saved or the user chose to drop them.
typedef LeaveCheck = FutureOr<bool> Function();

/// Forms with unsaved changes, by the `pageKey` of their route.
///
/// A form registers its check under `GoRouterState.pageKey` of the route
/// that built it (every `push` gets its own key) and removes it when
/// disposed; [onExit] is the `GoRoute.onExit` of such routes.
abstract final class LeaveGuards {
  static final _checks = <LocalKey, LeaveCheck>{};

  static void register(LocalKey key, LeaveCheck check) => _checks[key] = check;

  /// Page parts that hold their own typed data (`UnsavedGuard`: a card of the
  /// policy, a block of the settings of a declaration), by the `pageKey` of
  /// their route, in the order they came; they are asked after the form of the
  /// page ([register]).
  static final _parts = <LocalKey, List<LeaveCheck>>{};

  /// Registers [check] of a part of the page of [key] (`UnsavedGuard`).
  static void registerPart(LocalKey key, LeaveCheck check) =>
      (_parts[key] ??= []).add(check);

  /// The route each part of a page is on ([registerRoute]): a navigation to the
  /// same page with other parameters asks the parts on the route shown
  /// ([redirect]).
  static final _routes = <LeaveCheck, Route<Object?>>{};

  /// Sets the [route] of the part with [check] (`UnsavedGuard`); `null` removes
  /// it.
  static void registerRoute(LeaveCheck check, Route<Object?>? route) {
    if (route == null) {
      _routes.remove(check);
    } else {
      _routes[check] = route;
    }
  }

  static void unregisterPart(LocalKey key, LeaveCheck check) {
    final parts = _parts[key];
    if (parts == null) return;
    parts.remove(check);
    if (parts.isEmpty) _parts.remove(key);
  }

  /// Whether the page of [key] has a registered part ([registerPart]), so its
  /// route must ask ([onExit]).
  static bool hasParts(LocalKey key) => _parts[key]?.isNotEmpty ?? false;

  /// Removes [check] if it is still the one registered under [key] (a new
  /// page with the same key may have registered already).
  static void unregister(LocalKey key, LeaveCheck check) {
    if (_checks[key] == check) _checks.remove(key);
  }

  /// `GoRoute.onExit`: asks the form of the leaving route. Synchronous when
  /// there is no form or nothing to ask, so plain navigation stays
  /// immediate.
  static FutureOr<bool> onExit(BuildContext context, GoRouterState state) {
    final leave = _onExit(context, state);
    if (leave is! Future<bool>) return leave;
    asking.value++;
    return leave.whenComplete(() => asking.value--);
  }

  /// How many navigations are waiting for a page's answer about its unsaved
  /// changes ([onExit]). The browser history entry of a phone dialog that a
  /// navigation took over waits for it too (`PageBackKeys`): «Продовжити
  /// редагування» takes the entry back, and the new page takes its place.
  static final ValueNotifier<int> asking = ValueNotifier(0);

  static FutureOr<bool> _onExit(BuildContext context, GoRouterState state) {
    // A history step to the very address shown is not leaving: the browser
    // «Назад» over the history entry of a layer over the page (a module panel,
    // `ShellDockArea`) closes that layer. The form stays as it is and asks
    // nothing; otherwise «Записати і закрити» under the focus would save a
    // draft the user did not mean to save.
    if (_sameAddress(context)) return true;
    final check = _checks[state.pageKey];
    final parts = [...?_parts[state.pageKey]];
    if (_dialogChecks.isEmpty && parts.isEmpty) {
      return check == null ? true : check();
    }
    return () async {
      if (!await _askDialogs()) return false;
      if (check != null && !await check()) return false;
      for (final part in parts) {
        if (!await part()) return false;
      }
      return true;
    }();
  }

  /// The cards open in dialogs over the page, the lowest first. When the page
  /// under them is about to change (the browser «Назад», Ctrl+K, Alt+digit),
  /// `ClosesWithPage` removes their routes without asking. So [onExit] asks
  /// them first, the top-most first: a card with unsaved changes keeps the
  /// page, as a form with unsaved changes does.
  static final _dialogChecks = <LeaveCheck>[];

  /// Whether the browser shows a history entry with the very address of the
  /// page. This is the browser's doing, not the app's, whose `go`, `push` and
  /// `pop` carry the router's own state.
  static bool _sameAddress(BuildContext context) {
    final router = GoRouter.maybeOf(context);
    if (router == null) return false;
    final value = router.routeInformationProvider.value;
    if (value.state is RouteInformationState) return false;
    final coming = value.uri;
    // The address the browser shows for the current pages: a page pushed
    // over another (a form from its journal) has its own, while the
    // configuration keeps the address of the page under it.
    final config = router.routerDelegate.currentConfiguration;
    final shown =
        router.routeInformationParser.restoreRouteInformation(config)?.uri ??
        config.uri;
    return coming.path == shown.path &&
        coming.query == shown.query &&
        coming.fragment == shown.fragment;
  }

  /// `GoRouter.redirect`: a navigation to the page shown with other parameters
  /// of its address (`/settings?tab=rates` → `/settings?tab=interface`: the
  /// side menu, Ctrl+K, a link) is not an exit for go_router, so the `onExit`
  /// of its route is not asked, yet the page is rebuilt and what was typed on
  /// it is lost. Such a navigation first asks the parts of the page with typed
  /// data ([registerPart]) and the dialogs over it, as leaving does:
  /// «Продовжити редагування» keeps the address shown. Synchronous when there
  /// is nothing to ask.
  static FutureOr<String?> redirect(BuildContext context, GoRouterState state) {
    final router = GoRouter.maybeOf(context);
    if (router == null) return null;
    final shown = router.routerDelegate.currentConfiguration;
    final top = shown.matches.lastOrNull;
    if (top == null) return null;
    final now = shown.uri;
    final coming = state.uri;
    // Another page: its route's `onExit` asks; the same address: nothing.
    if (coming.path != now.path || coming == now) return null;
    // The parts on the page shown, regardless of its page key.
    final parts = [
      for (final MapEntry(key: check, value: route) in _routes.entries)
        if (route.isCurrent || _parts[top.pageKey]?.contains(check) == true)
          check,
    ];
    if (parts.isEmpty && _dialogChecks.isEmpty) return null;
    return () async {
      asking.value++;
      try {
        if (!await _askDialogs()) return now.toString();
        for (final part in parts) {
          if (!await part()) return now.toString();
        }
        return null;
      } finally {
        asking.value--;
      }
    }();
  }

  /// Asks every open form before the session ends («Вийти»): the dialogs over
  /// the page, then the forms and the parts of the pages. The end of a session
  /// takes the pages away without a navigation, so no `onExit` asks. `false` if
  /// the user keeps editing.
  static Future<bool> askAll() async {
    asking.value++;
    try {
      if (!await _askDialogs()) return false;
      for (final check in [
        ..._checks.values,
        for (final parts in _parts.values) ...parts,
      ]) {
        if (!await check()) return false;
      }
      return true;
    } finally {
      asking.value--;
    }
  }

  static void registerDialog(LeaveCheck check) => _dialogChecks.add(check);

  static void unregisterDialog(LeaveCheck check) => _dialogChecks.remove(check);

  static Future<bool> _askDialogs() async {
    for (final check in _dialogChecks.reversed.toList()) {
      if (!await check()) return false;
    }
    return true;
  }
}

/// The question about the unsaved changes of one page, open only once at a time
/// (`showUnsavedChangesDialog`: «Записати і закрити» / «Закрити без запису» /
/// «Продовжити редагування»).
///
/// A navigation that comes while the question is open (an address typed in the
/// browser, «Назад», a link, the side menu) neither leaves the page under it
/// nor asks again: the route's `onExit` calls [ask] too and gets the answer of
/// the open question. «Продовжити редагування» keeps the page, and the other
/// two go to the new address. Without this, a question opened by Esc would stay
/// over the next pages (the navigation would take the form's own close for an
/// agreement), and another navigation would ask a second time.
class LeaveQuestion {
  Future<bool>? _open;
  bool _joined = false;

  /// The question is open.
  bool get isOpen => _open != null;

  /// Asks [question] or, while a question is open, returns its answer: the
  /// caller is then a navigation that waits for it ([takeJoined]).
  Future<bool> ask(Future<bool> Function() question) {
    if (_open case final open?) {
      _joined = true;
      return open;
    }
    _joined = false;
    return _open = question().whenComplete(() => _open = null);
  }

  /// Called by the page's own close (Esc, «←») once its question is answered;
  /// returns whether a navigation took the answer too. The navigation then
  /// leaves the page, and the close must not go anywhere itself.
  bool takeJoined() {
    final joined = _joined;
    _joined = false;
    return joined;
  }
}
