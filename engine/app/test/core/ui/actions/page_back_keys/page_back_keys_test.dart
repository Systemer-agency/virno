// «Назад» without a browser button: the «←» of `PageFrame`, Esc outside a
// field, Alt+← and the system «назад» lead to the same place (the page
// underneath, or the parent route of a page opened directly), and a page's own
// keys come first. A synthetic router: no type of the model and no code of a
// module.
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/page_back_keys/page_back_keys.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/page_frame/page_frame.dart';
import 'package:oblik/core/ui/page_transition/page_transition.dart';
import 'package:oblik/core/ui/unload_guard.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/browser_history.dart';

class _App {
  _App(this.tester, this.router);

  final WidgetTester tester;
  final GoRouter router;

  /// How many times the route `/list/:id` was asked to leave (`onExit`).
  int asked = 0;

  /// What its `onExit` answers.
  bool allowLeave = true;

  /// How many times `/own` received its own Alt+←.
  int ownBack = 0;

  /// What the dialogs of `/dialogs` returned, in order (`null`: closed without
  /// a result).
  final results = <String?>[];

  /// Whether the asking dialog of `/dialogs` lets itself close, and how many
  /// times it was asked to.
  bool allowClose = false;
  int closeAsked = 0;

  /// The answer of `/dialogs` about its unsaved changes when a navigation
  /// leaves it (`LeaveGuards.onExit`); `null` if there is nothing to ask.
  Completer<bool>? leave;

  String get location => router.state.uri.toString();

  ScreenHarness get screen => ScreenHarness(tester);
  PageFrameHarness page(String route) => screen.page(route);
  PageBackKeysHarness get keys => screen.first(PageBackKeysHarness.kind);

  Future<void> push(String location) async {
    // ignore: unawaited_futures — the page stays open
    router.push<void>(location);
    await tester.pumpAndSettle();
  }

  Future<void> go(String location) async {
    router.go(location);
    await tester.pumpAndSettle();
  }
}

Future<_App> _pump(
  WidgetTester tester, {
  Size window = const Size(1280, 700),
  String initial = '/',
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  late final _App app;
  PageFrame frame(String title, {Widget? body}) =>
      PageFrame(title: title, child: body ?? const SizedBox.expand());
  final router = GoRouter(
    initialLocation: initial,
    // As `createRouter`: a popup menu on either navigator is a layer.
    observers: [MenuRouteLayers()],
    routes: [
      // Outside the shell, as the login screen.
      GoRoute(path: '/login', builder: (context, state) => const Text('Вхід')),
      ShellRoute(
        observers: [MenuRouteLayers()],
        builder: (context, state, child) =>
            PageBackKeys(child: Focus(autofocus: true, child: child)),
        routes: [
          GoRoute(
            path: '/',
            pageBuilder: (context, state) =>
                MenuPage(key: state.pageKey, child: frame('Розділ')),
          ),
          GoRoute(
            path: '/list',
            pageBuilder: (context, state) => MenuPage(
              key: state.pageKey,
              child: frame(
                'Список',
                body: Column(
                  children: [
                    const TextField(key: Key('search')),
                    Builder(
                      builder: (context) => OutlinedButton(
                        key: const Key('open-dialog'),
                        onPressed: () => showDialog<void>(
                          context: context,
                          builder: (_) => const AlertDialog(
                            key: Key('dialog'),
                            content: Text('Діалог'),
                          ),
                        ),
                        child: const Text('Діалог'),
                      ),
                    ),
                  ],
                ),
              ),
            ),
            routes: [
              GoRoute(
                path: ':id',
                onExit: (context, state) {
                  app.asked++;
                  return app.allowLeave;
                },
                builder: (context, state) => frame('Елемент'),
              ),
            ],
          ),
          PageBack.parentRoute(
            path: '/proc',
            to: (state) => '/',
            routes: [
              GoRoute(
                path: ':code',
                builder: (context, state) => frame('Обробка'),
              ),
            ],
          ),
          GoRoute(
            path: '/dialogs',
            onExit: LeaveGuards.onExit,
            pageBuilder: (context, state) {
              LeaveGuards.register(
                state.pageKey,
                () => app.leave?.future ?? true,
              );
              return MenuPage(
                key: state.pageKey,
                child: frame('Діалоги', body: _DialogButtons(() => app)),
              );
            },
          ),
          GoRoute(
            path: '/own',
            builder: (context, state) => CallbackShortcuts(
              bindings: {
                const SingleActivator(
                  LogicalKeyboardKey.arrowLeft,
                  alt: true,
                ): () =>
                    app.ownBack++,
              },
              child: Focus(autofocus: true, child: frame('Своя історія')),
            ),
          ),
        ],
      ),
    ],
  );
  addTearDown(router.dispose);
  app = _App(tester, router);
  await tester.pumpWidget(
    MaterialApp.router(theme: AppTheme.of(), routerConfig: router),
  );
  await tester.pumpAndSettle();
  return app;
}

/// The buttons of `/dialogs`: each opens a dialog through the seam.
class _DialogButtons extends StatelessWidget {
  const _DialogButtons(this.app);

  final _App Function() app;

  Widget _open(String key, Future<void> Function(BuildContext) open) => Builder(
    builder: (context) => OutlinedButton(
      key: Key(key),
      onPressed: () => open(context),
      child: Text(key),
    ),
  );

  static Widget _dialog(String key, {List<Widget> actions = const []}) =>
      Builder(
        builder: (context) => AlertDialog(
          key: Key(key),
          content: const Text('Діалог'),
          actions: actions,
        ),
      );

  static Widget _pop(String key, String result) => Builder(
    builder: (context) => TextButton(
      key: Key(key),
      onPressed: () => Navigator.of(context).pop(result),
      child: Text(key),
    ),
  );

  @override
  Widget build(BuildContext context) => Column(
    children: [
      _open('open-result', (context) async {
        app().results.add(
          await showAppDialog<String>(
            context,
            builder: (_) =>
                _dialog('result-dialog', actions: [_pop('result-ok', 'ok')]),
          ),
        );
      }),
      // A choice that opens a page (as «Створити на підставі»).
      _open('open-navigating', (context) async {
        final router = GoRouter.of(context);
        final chosen = await showAppDialog<String>(
          context,
          builder: (_) =>
              _dialog('navigating-dialog', actions: [_pop('go-item', '7')]),
        );
        if (chosen != null) router.go('/list/$chosen');
      }),
      // A dialog that opens another over itself (a picker, then a card).
      _open('open-stacked', (context) async {
        app().results.add(
          await showAppDialog<String>(
            context,
            builder: (_) => _dialog(
              'lower-dialog',
              actions: [
                Builder(
                  builder: (context) => TextButton(
                    key: const Key('open-upper'),
                    onPressed: () async => app().results.add(
                      await showAppDialog<String>(
                        context,
                        builder: (_) => _dialog('upper-dialog'),
                      ),
                    ),
                    child: const Text('open-upper'),
                  ),
                ),
              ],
            ),
          ),
        );
      }),
      // Choosing the page already shown (Ctrl+K on its own page).
      _open('open-staying', (context) async {
        final router = GoRouter.of(context);
        final chosen = await showAppDialog<String>(
          context,
          builder: (_) =>
              _dialog('staying-dialog', actions: [_pop('go-same', 'same')]),
        );
        if (chosen != null) router.go('/dialogs');
      }),
      _open('open-asking', (context) async {
        await showAppDialog<void>(
          context,
          // Behaves like a card: it never pops by itself; it asks, and closes
          // itself when it may.
          builder: (context) => PopScope(
            canPop: false,
            onPopInvokedWithResult: (didPop, _) {
              if (didPop) return;
              app().closeAsked++;
              if (app().allowClose) Navigator.of(context).pop();
            },
            child: _dialog('asking-dialog'),
          ),
        );
      }),
      _open('open-question', (context) async {
        await showUnsavedChangesDialog(
          context,
          title: 'Закрити?',
          message: 'Є зміни',
        );
      }),
      // A «⋮» of a page: a popup menu is a route, not a dialog.
      Builder(
        builder: (context) => PopupMenuButton<String>(
          key: const Key('popup'),
          onSelected: (value) => value == 'menu-go'
              // A choice that opens a page (as «Відкрити» of a row).
              ? GoRouter.of(context).go('/list/7')
              : app().results.add(value),
          child: const Text('⋮'),
          itemBuilder: (_) => const [
            PopupMenuItem(value: 'menu-item', child: Text('Пункт меню')),
            PopupMenuItem(value: 'menu-go', child: Text('Відкрити')),
          ],
        ),
      ),
      _open('open-sheet', (context) async {
        app().results.add(
          await showAppDialog<String>(
            context,
            builder: (_) =>
                AppSheet(title: 'Створити', child: _pop('sheet-item', 'item')),
          ),
        );
      }),
    ],
  );
}

void main() {
  for (final (name, window) in [
    ('1280×700', const Size(1280, 700)),
    ('a phone', WindowSize.phone),
  ]) {
    testWidgets('$name: a section of the menu has no «←»; over it a page has '
        '«←» «Назад», and it goes back', (tester) async {
      final app = await _pump(tester, window: window);
      expect(app.page('/').backButton, isNotShown);

      await app.push('/list');
      final back = app.page('/list').backButton;
      expect(back, isShown);
      expect(back.tooltip, 'Назад (Esc)');
      await back.tap();
      expect(app.location, '/');
      expect(app.page('/').backButton, isNotShown);
    });
  }

  testWidgets('opened directly, a page goes to its parent route: the nested '
      'route under it, or the parent without a page of its own', (
    tester,
  ) async {
    final app = await _pump(tester, initial: '/list/7');
    await app.page('/list/:id').backButton.tap();
    expect(app.location, '/list');
    // `/list` is a separate section, with nothing above it.
    expect(app.page('/list').backButton, isNotShown);

    await app.go('/proc/run');
    expect(app.page('/proc/:code').backButton, isShown);
    await app.page('/proc/:code').backButton.tap();
    expect(app.location, '/');

    // The parent itself leads to its page.
    await app.go('/proc');
    expect(app.location, '/');
  });

  testWidgets('Esc outside a field and Alt+← go back; in a text field Esc is '
      'the field\'s', (tester) async {
    final app = await _pump(tester);
    await app.push('/list');
    await app.screen.byKey(TextFieldHarness.kind, const Key('search')).focus();
    await app.screen.keys.escape();
    expect(app.location, '/list');
    await app.screen.keys.back();
    expect(app.location, '/');

    await app.push('/list');
    await app.screen.keys.escape();
    expect(app.location, '/');

    // On a section of the menu the keys go on: nowhere to go back.
    await app.screen.keys.escape();
    await app.screen.keys.back();
    expect(app.location, '/');
  });

  testWidgets('a page that handles Alt+← itself gets it, not the global '
      '«Назад»; Esc it leaves to «Назад»', (tester) async {
    final app = await _pump(tester);
    await app.push('/own');
    await app.screen.keys.back();
    expect(app.ownBack, 1);
    expect(app.location, '/own');
    await app.screen.keys.escape();
    expect(app.ownBack, 1);
    expect(app.location, '/');
  });

  testWidgets('every way back asks the route first (unsaved changes): «←», '
      'Esc, Alt+←, the system «назад»', (tester) async {
    final app = await _pump(tester, initial: '/list/7');
    app.allowLeave = false;
    await app.page('/list/:id').backButton.tap();
    await app.screen.keys.escape();
    await app.screen.keys.back();
    await app.keys.systemBack();
    expect(app.asked, 4);
    expect(app.location, '/list/7');

    app.allowLeave = true;
    expect(await app.keys.systemBack(), isTrue);
    expect(app.location, '/list');
  });

  testWidgets('a dialog holds the keyboard: Alt+← does nothing, Esc closes '
      'only the dialog', (tester) async {
    final app = await _pump(tester);
    await app.push('/list');
    await app.screen.button(const Key('open-dialog')).tap();
    expect(app.screen.byKey(WidgetHarness.kind, const Key('dialog')), isShown);
    await app.screen.keys.back();
    expect(app.location, '/list');
    expect(app.screen.byKey(WidgetHarness.kind, const Key('dialog')), isShown);
    await app.screen.keys.escape();
    expect(
      app.screen.byKey(WidgetHarness.kind, const Key('dialog')),
      isNotShown,
    );
    expect(app.location, '/list');
  });

  // Anything open over a page that is not a route (the drawer «☰», results laid
  // over the page) closes before the page, the topmost first.
  testWidgets('the system «назад» closes the layers over the page first, '
      'the last opened first; then the page', (tester) async {
    addTearDown(BackLayers.reset);
    final app = await _pump(tester);
    await app.push('/list');
    final closed = <String>[];
    late BackLayer results;
    late BackLayer sheet;
    results = BackLayers.open(
      onBack: () {
        closed.add('results');
        results.close();
      },
    );
    // A layer that does not remove itself: a «назад» never gets stuck on it.
    sheet = BackLayers.open(onBack: () => closed.add('sheet'));
    expect(await app.keys.systemBack(), isTrue);
    expect(closed, ['sheet']);
    expect(sheet.isOpen, isFalse);
    expect(app.location, '/list');
    expect(await app.keys.systemBack(), isTrue);
    expect(closed, ['sheet', 'results']);
    expect(app.location, '/list');
    expect(BackLayers.any, isFalse);
    expect(await app.keys.systemBack(), isTrue);
    expect(app.location, '/');
  });

  test('a layer closed out of turn leaves the others; closing twice is '
      'nothing', () {
    addTearDown(BackLayers.reset);
    final order = <String>[];
    final a = BackLayers.open(onBack: () => order.add('a'));
    final b = BackLayers.open(onBack: () => order.add('b'));
    expect(BackLayers.count.value, 2);
    b.close();
    b.close();
    expect(BackLayers.count.value, 1);
    expect(BackLayers.closeTop(), isTrue);
    expect(order, ['a']);
    expect(a.isOpen, isFalse);
    expect(BackLayers.closeTop(), isFalse);
  });

  testWidgets('the system «назад» goes the way of «←»; on a section of the '
      'menu it is the system\'s', (tester) async {
    final app = await _pump(tester);
    await app.push('/list');
    expect(await app.keys.systemBack(), isTrue);
    expect(app.location, '/');
    await app.go('/proc/run');
    expect(await app.keys.systemBack(), isTrue);
    expect(app.location, '/');
    expect(await app.keys.systemBack(), isFalse);
  });

  // The interface is the same in a browser, in the window of an installed
  // program and in the desktop build: nothing depends on the platform.
  for (final platform in TargetPlatform.values) {
    testWidgets('${platform.name}: the same «←» by the same rule', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = platform;
      try {
        final app = await _pump(tester, initial: '/list/7');
        expect(app.page('/list/:id').backButton, isShown);
        await app.page('/list/:id').backButton.tap();
        expect(app.location, '/list');
        expect(app.page('/list').backButton, isNotShown);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });
  }

  // In a browser, «назад» walks the history of the browser; without an entry
  // there for a phone dialog (a separate page), «назад» would leave the page
  // and take the dialog with it. One rule at every width: a desktop window is a
  // layer just as a phone page is.
  for (final (width, window) in [
    ('1440×900', const Size(1440, 900)),
    ('a phone', WindowSize.phone),
  ]) {
    group('a browser, $width: a dialog of the seam is a layer', () {
      Future<(_App, BrowserHistory)> open(WidgetTester tester) async {
        addTearDown(BackLayers.reset);
        final history = browserHistory(tester);
        final app = await _pump(tester, window: window);
        await app.go('/dialogs');
        expect(history.paths, ['/', '/dialogs']);
        return (app, history);
      }

      WidgetHarness dialog(_App app, String key) =>
          app.screen.byKey(WidgetHarness.kind, Key(key));

      testWidgets('«назад» of the browser closes the dialog, as a cancel; the '
          'page stays, no entry is left', (tester) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-result')).tap();
        expect(dialog(app, 'result-dialog'), isShown);
        expect(history.paths, ['/', '/dialogs', '/dialogs']);

        await history.personBack();
        expect(dialog(app, 'result-dialog'), isNotShown);
        expect(app.results, [null]);
        expect(app.location, '/dialogs');
        expect(history.paths, ['/', '/dialogs']);
        expect(history.backs, 0, reason: 'the browser took the entry itself');

        // The next «назад» is the page's.
        await history.personBack();
        expect(app.location, '/');
      });

      testWidgets('closed by Esc or by a choice it takes its entry back', (
        tester,
      ) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-result')).tap();
        await app.screen.keys.escape();
        expect(dialog(app, 'result-dialog'), isNotShown);
        expect(history.paths, ['/', '/dialogs']);

        await app.screen.button(const Key('open-result')).tap();
        await app.screen.button(const Key('result-ok')).tap();
        expect(app.results, [null, 'ok']);
        expect(history.paths, ['/', '/dialogs']);
        expect((history.pushes, history.backs), (2, 2));
        expect(app.location, '/dialogs');
      });

      testWidgets('a choice that opens a page: the page takes the place of the '
          'entry; «назад» from it is the page under the dialog', (
        tester,
      ) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-navigating')).tap();
        await app.screen.button(const Key('go-item')).tap();
        expect(app.location, '/list/7');
        expect(history.paths, ['/', '/dialogs', '/list/7']);
        expect(history.backs, 0, reason: 'no «назад» racing the new page');

        await history.personBack();
        expect(app.location, '/dialogs');
        await history.personBack();
        expect(app.location, '/');
      });

      testWidgets('a dialog over a dialog: one entry; «назад» closes them one '
          'at a time, then the page\'s', (tester) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-stacked')).tap();
        await app.screen.button(const Key('open-upper')).tap();
        expect(dialog(app, 'upper-dialog'), isShown);
        expect(history.paths, ['/', '/dialogs', '/dialogs']);

        await history.personBack();
        expect(dialog(app, 'upper-dialog'), isNotShown);
        expect(dialog(app, 'lower-dialog'), isShown);
        expect(history.paths, ['/', '/dialogs', '/dialogs']);

        await history.personBack();
        expect(dialog(app, 'lower-dialog'), isNotShown);
        expect(app.results, [null, null]);
        expect(history.paths, ['/', '/dialogs']);
        await history.personBack();
        expect(app.location, '/');
      });

      // The entry must be taken back: one handed to a page that did not come
      // would stay a «назад» on the same page.
      testWidgets('a choice of the page shown: the entry is taken back', (
        tester,
      ) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-staying')).tap();
        expect(history.paths, ['/', '/dialogs', '/dialogs']);
        await app.screen.button(const Key('go-same')).tap();
        expect(app.location, '/dialogs');
        expect(history.paths, ['/', '/dialogs']);
        await history.personBack();
        expect(app.location, '/');
      });

      for (final stay in [true, false]) {
        testWidgets(
          'a choice that opens a page over unsaved changes, '
          '${stay ? '«Продовжити редагування»: the entry is taken back' : 'leaving: the page takes the place of the entry'}',
          (tester) async {
            final (app, history) = await open(tester);
            app.leave = Completer<bool>();
            await app.screen.button(const Key('open-navigating')).tap();
            await app.screen.button(const Key('go-item')).tap();
            expect(app.location, '/dialogs', reason: 'the page asks');
            expect(LeaveGuards.asking.value, 1);
            expect(history.paths, ['/', '/dialogs', '/dialogs']);

            app.leave!.complete(!stay);
            await app.screen.settle();
            expect(LeaveGuards.asking.value, 0);
            app.leave = null;
            if (stay) {
              expect(app.location, '/dialogs');
              expect(history.paths, ['/', '/dialogs']);
              await history.personBack();
              expect(app.location, '/');
            } else {
              expect(app.location, '/list/7');
              expect(history.paths, ['/', '/dialogs', '/list/7']);
              expect(history.backs, 0);
              await history.personBack();
              expect(app.location, '/dialogs');
              await history.personBack();
              expect(app.location, '/');
            }
          },
        );
      }

      testWidgets(
        'a dialog that asks before it closes stays a layer: its entry '
        'comes back',
        (tester) async {
          final (app, history) = await open(tester);
          await app.screen.button(const Key('open-asking')).tap();
          await history.personBack();
          expect(app.closeAsked, 1);
          expect(dialog(app, 'asking-dialog'), isShown);
          expect(app.location, '/dialogs');
          expect(history.paths, ['/', '/dialogs', '/dialogs']);

          app.allowClose = true;
          await history.personBack();
          expect(app.closeAsked, 2);
          expect(dialog(app, 'asking-dialog'), isNotShown);
          expect(app.location, '/dialogs');
          expect(history.paths, ['/', '/dialogs']);
        },
      );

      testWidgets('a bottom sheet the same way', (tester) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-sheet')).tap();
        expect(app.screen.first(AppSheetHarness.kind), isShown);
        expect(history.paths, ['/', '/dialogs', '/dialogs']);
        await history.personBack();
        expect(app.screen.first(AppSheetHarness.kind), isNotShown);
        expect(app.results, [null]);
        expect(app.location, '/dialogs');
        expect(history.paths, ['/', '/dialogs']);
      });

      testWidgets('a popup menu «⋮»: «назад» closes it, the page stays; '
          'a choice and Esc take the entry back', (tester) async {
        final (app, history) = await open(tester);
        Future<void> openMenu() => app.screen.button(const Key('popup')).tap();
        final menu = MenuHarness(tester);

        await openMenu();
        expect(menu.labels, ['Пункт меню', 'Відкрити']);
        expect(history.paths, ['/', '/dialogs', '/dialogs']);
        await history.personBack();
        expect(menu.isOpen, isFalse);
        expect(app.location, '/dialogs');
        expect(history.paths, ['/', '/dialogs']);

        await openMenu();
        await menu.entry('Пункт меню').tap();
        expect(app.results, ['menu-item']);
        expect(history.paths, ['/', '/dialogs']);

        await openMenu();
        await app.screen.keys.escape();
        expect(menu.isOpen, isFalse);
        expect(history.paths, ['/', '/dialogs']);
        expect(BackLayers.any, isFalse);
        await history.personBack();
        expect(app.location, '/');
      });

      testWidgets('a choice of a popup menu that opens a page: the page takes '
          'the place of the entry, no dead «назад»', (tester) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('popup')).tap();
        await MenuHarness(tester).entry('Відкрити').tap();
        expect(app.location, '/list/7');
        expect(history.paths, ['/', '/dialogs', '/list/7']);
        expect(history.backs, 0, reason: 'no «назад» racing the new page');
        expect(BackLayers.any, isFalse);

        await history.personBack();
        expect(app.location, '/dialogs');
        await history.personBack();
        expect(app.location, '/');
      });

      // Esc and the browser's «назад» at once, before the frame that takes the
      // entry back: live, the «назад» must not stay on the same page.
      testWidgets('a popup menu closed by Esc and «назад» at once: one '
          '«назад» is the page before', (tester) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('popup')).tap();
        expect(history.paths, ['/', '/dialogs', '/dialogs']);
        await app.screen.keys.pressBeforeFrame(LogicalKeyboardKey.escape);
        expect(BackLayers.any, isFalse);
        await history.personBack();
        expect(MenuHarness(tester).isOpen, isFalse);
        expect(app.location, '/');
        expect(history.paths, ['/']);
      });

      // The session ends while «⋮» is open: the navigator of the pages goes
      // away with the shell and tells no observer about its menu.
      testWidgets('the shell gone with a popup menu open (the login screen): '
          'no layer is left to take a «назад» after the next login', (
        tester,
      ) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('popup')).tap();
        expect(BackLayers.any, isTrue);
        await app.go('/login');
        expect(app.keys, isNotShown);
        expect(BackLayers.any, isFalse);

        final pushes = history.pushes;
        await app.go('/dialogs');
        expect(history.pushes, pushes, reason: 'no entry of a stale layer');
        await history.personBack();
        expect(app.location, '/login');
      });

      testWidgets('the question about leaving a page is no layer: it answers '
          'the navigation that asked it', (tester) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-question')).tap();
        expect(app.screen.unsavedDialog(), isShown);
        expect(history.pushes, 0);
      });

      testWidgets('closed by Esc: the entry is taken back, «назад» is the page '
          'before; «вперед» does not open what was closed', (tester) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-result')).tap();
        await app.screen.keys.escape();
        expect(dialog(app, 'result-dialog'), isNotShown);
        expect(history.paths, ['/', '/dialogs']);

        await history.personForward();
        expect(dialog(app, 'result-dialog'), isNotShown);
        expect(app.location, '/dialogs');
        expect(BackLayers.any, isFalse);

        await history.personBack();
        await history.personBack();
        expect(app.location, '/');
      });

      testWidgets('closed by «назад»: «вперед» does not open it again', (
        tester,
      ) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-result')).tap();
        await history.personBack();
        expect(dialog(app, 'result-dialog'), isNotShown);

        await history.personForward();
        expect(dialog(app, 'result-dialog'), isNotShown);
        expect(app.location, '/dialogs');
        expect(app.results, [null]);
        expect(BackLayers.any, isFalse);
      });

      testWidgets('closed and opened again before the browser went back: the '
          'new entry waits for that «назад», none is left over', (
        tester,
      ) async {
        final (app, history) = await open(tester);
        await app.screen.button(const Key('open-result')).tap();
        expect(history.pushes, 1);
        history.holdBacks = true;
        await app.screen.keys.escape();
        await app.screen.button(const Key('open-result')).tap();
        expect(dialog(app, 'result-dialog'), isShown);
        expect(history.pushes, 1, reason: 'no entry racing the browser');

        await history.releaseBacks();
        expect(history.pushes, 2);
        expect(history.paths, ['/', '/dialogs', '/dialogs']);
        expect(history.entries, hasLength(3), reason: 'nothing ahead');

        await history.personBack();
        expect(dialog(app, 'result-dialog'), isNotShown);
        expect(app.location, '/dialogs');
        await history.personBack();
        expect(app.location, '/');
      });
    });
  }

  // A build with its own window (Linux, Windows) has no «Назад» of a browser:
  // the layers add no entry anywhere, Esc closes the dialog as usual, and the
  // system «назад» (`popRoute`) closes it through the navigator.
  testWidgets('a build with its own window, 1440×900: a dialog is no layer of '
      'a history; Esc and the system «назад» close it, then the page', (
    tester,
  ) async {
    addTearDown(BackLayers.reset);
    expect(BackHistory.current.browser, isFalse);
    final app = await _pump(tester, window: const Size(1440, 900));
    await app.go('/list');
    await app.push('/dialogs');
    await app.screen.button(const Key('open-result')).tap();
    WidgetHarness shown() =>
        app.screen.byKey(WidgetHarness.kind, const Key('result-dialog'));
    expect(shown(), isShown);
    expect(BackLayers.any, isFalse);
    await app.screen.keys.escape();
    expect(shown(), isNotShown);
    expect(app.location, '/dialogs');

    await app.screen.button(const Key('open-result')).tap();
    expect(await app.keys.systemBack(), isTrue);
    expect(shown(), isNotShown);
    expect(app.results, [null, null]);
    expect(app.location, '/dialogs');
    expect(await app.keys.systemBack(), isTrue);
    expect(app.location, '/list');
  });

  // In the program window on Linux and Windows nothing else handles the button;
  // a browser walks its history with it on its own.
  testWidgets('the side button «назад» of the mouse: the menu, the dialog, '
      'the page — one a press', (tester) async {
    addTearDown(BackLayers.reset);
    final app = await _pump(tester, window: const Size(1440, 900));
    await app.go('/list');
    await app.push('/dialogs');
    final menu = MenuHarness(tester);
    await app.screen.button(const Key('popup')).tap();
    expect(menu.isOpen, isTrue);
    await app.keys.mouseBack(const Offset(1400, 850));
    expect(menu.isOpen, isFalse);
    expect(app.location, '/dialogs');
    await app.screen.button(const Key('open-result')).tap();
    await app.keys.mouseBack(const Offset(1400, 850));
    expect(
      app.screen.byKey(WidgetHarness.kind, const Key('result-dialog')),
      isNotShown,
    );
    expect(app.location, '/dialogs');
    await app.keys.mouseBack();
    expect(app.location, '/list');
  });

  testWidgets('a browser goes back by the side button itself: the program '
      'does nothing', (tester) async {
    addTearDown(BackLayers.reset);
    browserHistory(tester);
    final app = await _pump(tester);
    await app.push('/list');
    await app.keys.mouseBack();
    expect(app.location, '/list');
  });
}
