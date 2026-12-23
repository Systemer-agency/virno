import 'dart:async';

import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

/// The address the router shows now (`/help/…?q=…`), read when an action runs
/// (the help's «Назад», «Увійти» on a page of the book) without creating a
/// dependency. `GoRouterState.of` ties the widget to the router state and, from
/// its first call on, rebuilds it on every change of the address and of the
/// page over it (`test/architecture/router_state_test.dart`).
String routerLocation(BuildContext context) =>
    GoRouter.of(context).state.uri.toString();

/// Opens the page [location] over the current one (`context.push`) and
/// completes when it is closed: with its result if it is popped, or with `null`
/// if navigation takes it away (the menu, Ctrl+K, a typed address: `go` to this
/// page or elsewhere).
///
/// An action that opens a form and waits for it (the cursor then returns to the
/// form's row and the list is read again) stays busy while it waits. The future
/// of `push` completes only when the page is popped, so a form left through
/// `go` would keep the action busy forever, with a spinner on its button and
/// every other command of the page disabled (as «Створити (Ins)» of
/// «Контрагенти» after going back to the list by its address). Here the wait
/// also ends once the page that opened the form is shown again or is gone.
Future<T?> pushPage<T extends Object?>(
  BuildContext context,
  String location, {
  Object? extra,
}) {
  final router = GoRouter.of(context);
  final route = ModalRoute.of(context);
  final done = Completer<T?>();
  final delegate = router.routerDelegate;
  void check() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (done.isCompleted || route == null) return;
      if (route.isActive && !route.isCurrent) return;
      delegate.removeListener(check);
      done.complete(null);
    });
  }

  router
      .push<T>(location, extra: extra)
      .then(
        (value) {
          delegate.removeListener(check);
          if (!done.isCompleted) done.complete(value);
        },
        onError: (Object e, StackTrace s) {
          delegate.removeListener(check);
          if (!done.isCompleted) done.completeError(e, s);
        },
      );
  if (route != null) delegate.addListener(check);
  return done.future;
}
