// At every width, the browser's «Назад» closes the open menu first: a
// `MenuAnchor` menu is an overlay no navigator sees, and `BackMenuAnchor` makes
// it a layer of «назад».
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/back_menu_anchor/back_menu_anchor.dart';
import 'package:oblik/core/ui/actions/page_back_keys/page_back_keys.dart';
import 'package:oblik/core/ui/page_transition/page_transition.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/browser_history.dart';
import 'back_menu_anchor_harness.dart';

class _App {
  _App(this.router);
  final GoRouter router;
  final chosen = <String>[];
  bool shown = true;

  /// A spot on the page that has the keyboard focus before the menu opens.
  final field = FocusNode(debugLabel: 'field');
  String get location => router.state.uri.toString();
}

Future<_App> _pump(WidgetTester tester, Size window) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  addTearDown(BackLayers.reset);
  late final _App app;
  final router = GoRouter(
    initialLocation: '/',
    routes: [
      ShellRoute(
        builder: (context, state, child) => PageBackKeys(child: child),
        routes: [
          GoRoute(
            path: '/',
            pageBuilder: (context, state) =>
                MenuPage(key: state.pageKey, child: const SizedBox.expand()),
          ),
          GoRoute(
            path: '/page',
            pageBuilder: (context, state) => MenuPage(
              key: state.pageKey,
              child: Scaffold(
                // The page's own Esc, as a form has it («Закрити документ»).
                body: CallbackShortcuts(
                  bindings: {
                    const SingleActivator(LogicalKeyboardKey.escape): () =>
                        app.chosen.add('page-esc'),
                  },
                  child: StatefulBuilder(
                    builder: (context, setState) => Row(
                      children: [
                        Focus(
                          focusNode: app.field,
                          child: const SizedBox.square(dimension: 10),
                        ),
                        if (app.shown)
                          BackMenuAnchor(
                            controller: MenuController(),
                            menuChildren: [
                              MenuItemButton(
                                onPressed: () => app.chosen.add('a'),
                                child: const Text('Пункт'),
                              ),
                            ],
                            builder: (context, controller, _) => TextButton(
                              onPressed: () => controller.isOpen
                                  ? controller.close()
                                  : controller.open(),
                              child: const Text('⋮'),
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    ],
  );
  addTearDown(router.dispose);
  app = _App(router);
  addTearDown(app.field.dispose);
  await tester.pumpWidget(
    MaterialApp.router(theme: AppTheme.of(), routerConfig: router),
  );
  router.go('/page');
  await tester.pumpAndSettle();
  return app;
}

void main() {
  for (final (width, window) in [
    ('1440×900', const Size(1440, 900)),
    ('a phone', WindowSize.phone),
  ]) {
    group('a browser, $width', () {
      testWidgets('«назад» closes the open menu, the page stays; the next '
          'one is the page\'s', (tester) async {
        final history = browserHistory(tester);
        final app = await _pump(tester, window);
        final menu = ScreenHarness(tester).first(BackMenuAnchorHarness.kind);
        expect(history.paths, ['/', '/page']);
        await menu.toggle();
        expect(menu.isOpen, isTrue);
        expect(history.paths, ['/', '/page', '/page']);

        await history.personBack();
        expect(menu.isOpen, isFalse);
        expect(app.location, '/page');
        expect(history.paths, ['/', '/page']);
        await history.personBack();
        expect(app.location, '/');
      });

      testWidgets('closed by a choice, a click beside it or its button it '
          'takes its entry back', (tester) async {
        final history = browserHistory(tester);
        final app = await _pump(tester, window);
        final menu = ScreenHarness(tester).first(BackMenuAnchorHarness.kind);
        await menu.toggle();
        await menu.choose('Пункт');
        expect(app.chosen, ['a']);
        expect(history.paths, ['/', '/page']);

        await menu.toggle();
        await menu.tapBeside();
        expect(menu.isOpen, isFalse);
        expect(history.paths, ['/', '/page']);

        await menu.toggle();
        await menu.toggle();
        expect(history.paths, ['/', '/page']);
        expect(app.location, '/page');
        expect(BackLayers.any, isFalse);
      });
    });
  }

  // If a menu opened by a click left the keyboard on the page, Esc would also
  // reach the page, and «⋮» of a form would close the form together with the
  // menu.
  testWidgets('Esc closes the menu a click opened, not the page; the '
      'keyboard comes back where it was', (tester) async {
    final app = await _pump(tester, const Size(1440, 900));
    final menu = ScreenHarness(tester).first(BackMenuAnchorHarness.kind);
    app.field.requestFocus();
    await tester.pump();
    await menu.toggle();
    expect(menu.isOpen, isTrue);
    await menu.keys.escape();
    expect(menu.isOpen, isFalse);
    expect(app.chosen, isEmpty);
    expect(app.field.hasPrimaryFocus, isTrue);
    // The next Esc is the page's.
    await menu.keys.escape();
    expect(app.chosen, ['page-esc']);
  });

  testWidgets('gone with its menu open it leaves no layer', (tester) async {
    browserHistory(tester);
    final app = await _pump(tester, const Size(1440, 900));
    final menu = ScreenHarness(tester).first(BackMenuAnchorHarness.kind);
    await menu.toggle();
    expect(BackLayers.any, isTrue);
    app.shown = false;
    // The page builds again without the anchor.
    app.router.refresh();
    await tester.pumpAndSettle();
    expect(BackLayers.any, isFalse);
  });

  testWidgets('a build with its own window: the system «назад» closes the '
      'menu, the page stays', (tester) async {
    expect(BackHistory.current.browser, isFalse);
    final app = await _pump(tester, const Size(1440, 900));
    final menu = ScreenHarness(tester).first(BackMenuAnchorHarness.kind);
    await menu.toggle();
    expect(await tester.binding.handlePopRoute(), isTrue);
    await tester.pumpAndSettle();
    expect(menu.isOpen, isFalse);
    expect(app.location, '/page');
    expect(BackLayers.any, isFalse);
  });
}
