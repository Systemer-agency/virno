// Tests `UnsavedGuard` on a router page. Navigating to the same page with other
// address parameters (from the side menu, Ctrl+K, or a link to
// `/settings?tab=interface` from «Курси валют» with a rate typed) is not an
// exit for go_router, so `onExit` is not asked, yet the page is built anew and
// the typed data is gone. So the router asks the page first
// (`LeaveGuards.redirect`): «Продовжити редагування» keeps the address and the
// data, «Закрити без запису» leaves.
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/unload_guard.dart';
import 'package:oblik/core/ui/unsaved_guard/unsaved_guard.dart';

import '../../../harness_core/harness.dart';
import 'unsaved_guard_harness.dart';

var _dirty = false;
var _discarded = 0;

GoRouter _router() => GoRouter(
  initialLocation: '/settings?tab=rates',
  redirect: LeaveGuards.redirect,
  routes: [
    GoRoute(
      path: '/settings',
      onExit: LeaveGuards.onExit,
      // The page key follows its parameters, as for a page whose tab is in its
      // address.
      pageBuilder: (context, state) => MaterialPage(
        key: ValueKey(state.uri.toString()),
        child: Scaffold(
          body: UnsavedGuard(
            dirty: () => _dirty,
            save: null,
            discard: () {
              _dirty = false;
              _discarded++;
            },
            title: 'Закрити курси валют?',
            message: 'Курс введено і не встановлено.',
            child: Text('Вкладка ${state.uri.queryParameters['tab']}'),
          ),
        ),
      ),
    ),
  ],
);

void main() {
  testWidgets('another tab of the same page by its address asks while '
      'something is typed; «Продовжити редагування» keeps the address', (
    tester,
  ) async {
    _dirty = true;
    _discarded = 0;
    final router = _router();
    addTearDown(router.dispose);
    await tester.pumpWidget(MaterialApp.router(routerConfig: router));
    await tester.pumpAndSettle();
    final screen = ScreenHarness(tester);

    router.go('/settings?tab=interface');
    await tester.pumpAndSettle();
    final guard = screen.first(UnsavedGuardHarness.kind);
    expect(guard.question, isShown);
    await guard.question.stay();
    expect(
      router.routerDelegate.currentConfiguration.uri.toString(),
      '/settings?tab=rates',
    );
    expect(screen, showsText('Вкладка rates'));
    expect(_discarded, 0);

    router.go('/settings?tab=interface');
    await tester.pumpAndSettle();
    await screen.first(UnsavedGuardHarness.kind).question.discard();
    expect(_discarded, 1);
    expect(screen, showsText('Вкладка interface'));
  });

  testWidgets('nothing typed: the other tab opens at once', (tester) async {
    _dirty = false;
    final router = _router();
    addTearDown(router.dispose);
    await tester.pumpWidget(MaterialApp.router(routerConfig: router));
    await tester.pumpAndSettle();
    router.go('/settings?tab=interface');
    await tester.pumpAndSettle();
    expect(ScreenHarness(tester), showsText('Вкладка interface'));
  });
}
