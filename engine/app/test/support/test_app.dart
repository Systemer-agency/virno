import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:oblik/core/ui/focus_action_guard.dart';
import 'package:oblik/app.dart';
import 'package:oblik/bootstrap.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/session_token.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/features/help/help_source.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/router.dart';

import 'fake_change_feed.dart';
import 'fake_help.dart';
import 'fake_rpc.dart';
import 'test_theme.dart';

/// Handle returned by [pumpApp]. Its harnesses (`app.screen`,
/// `app.harness(kind)`, `app.shell` …) come from `test/harness_core/harness.dart`.
class TestApp {
  TestApp(this.router, this.store, this.feed, this.container, this.tester);

  final GoRouter router;
  final MemoryKeyValueStore store;

  /// The change feed of the server the client polls (`changes.since`).
  final FakeChangeFeed feed;

  /// The app's providers (among them the poller of [feed]).
  final ProviderContainer container;

  /// The tester of the test that pumped the app (for its harnesses).
  final WidgetTester tester;

  /// Location of the top-most page (including pushed ones).
  String get location => router.state.uri.toString();

  /// The OS tells the app its lifecycle [state]: a tab or a window in the
  /// background, a minimized window, back in front. The binding steps through
  /// the states in between, as on a device; [pumpApp] returns the app to the
  /// front after the test.
  Future<void> lifecycle(AppLifecycleState state) async {
    await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      SystemChannels.lifecycle.name,
      SystemChannels.lifecycle.codec.encodeMessage(state.toString()),
      (_) {},
    );
    await tester.pump();
  }

  /// An address typed in the browser's address bar, or «Назад» / «Вперед»: the
  /// engine reports the new route to the router, as the web does on `popstate`
  /// (`pushRouteInformation` of `flutter/navigation`). The page's `onExit` is
  /// asked, as for any navigation.
  Future<void> typeAddress(String location) async {
    await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      SystemChannels.navigation.name,
      SystemChannels.navigation.codec.encodeMethodCall(
        MethodCall('pushRouteInformation', {
          'location': location,
          'state': null,
        }),
      ),
      (_) {},
    );
    await tester.pumpAndSettle();
  }
}

/// Pumps the whole application (shell + router) on a desktop-sized surface
/// ([window], 1600×1000 by default) with [rpc] as the server. Feature tests may
/// pass extra provider [overrides] (e.g. a fake file picker). The side menu
/// starts as the strip of icons, as for a new user; a test about the whole panel
/// beside the page pins it ([pinnedMenu]). The client
/// modules are those of `lib/modules.dart`, as `main.dart` passes them to
/// `runOblik`; a test of a build without some of them passes its own [modules].
/// The provider scope is the one `runOblik` builds (`clientApp`,
/// `bootstrap.dart`), so the test has whatever the startup gives the providers.
Future<TestApp> pumpApp(
  WidgetTester tester,
  FakeRpc rpc, {
  String location = '/',
  Map<String, String> store = const {'session.period': '2026-03'},
  List<Override> overrides = const [],
  HelpSource? help,
  List<ClientModule>? modules,
  Size window = const Size(1600, 1000),
  bool pinnedMenu = false,
}) async {
  await initializeDateFormatting('uk_UA');
  // As runOblik: the engine's late «focus» the keeper noted is dropped.
  FocusActionGuard.install(tester.binding.platformDispatcher);
  addTearDown(FocusActionGuard.reset);
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  WorkingPeriodNotifier.now = () => DateTime(2026, 3, 20);

  // A test that sent the app to the background does not leave it there.
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      SystemChannels.lifecycle.name,
      SystemChannels.lifecycle.codec.encodeMessage(
        AppLifecycleState.resumed.toString(),
      ),
      (_) {},
    ),
  );
  final active = modules ?? clientModules;
  final router = createRouter(
    initialLocation: location,
    modules: ActiveModules(active),
  );
  addTearDown(router.dispose);
  // The suite's theme (OBLIK_TEST_THEME) unless the test stores one.
  final kv = MemoryKeyValueStore({
    StoreKeys.themeVariant: testThemeVariant.name,
    if (pinnedMenu) 'ui.navCollapsed': 'false',
    ...store,
  });
  final feed = FakeChangeFeed()..install(rpc);
  // The token of the client: the fake reports a 1007 with the token the
  // call went with, as the HTTP client does.
  final token = SessionToken();
  rpc.tokenOf = () => token.value;
  // Starts as runOblik does (`clientApp`), with the environment of a test.
  await tester.pumpWidget(
    clientApp(
      modules: active,
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        sessionTokenProvider.overrideWithValue(token),
        keyValueStoreProvider.overrideWithValue(kv),
        routerProvider.overrideWithValue(router),
        helpSourceProvider.overrideWithValue(help ?? FakeHelpSource()),
        ...overrides,
      ],
    ),
  );
  final container = ProviderScope.containerOf(
    tester.element(find.byType(OblikApp)),
    listen: false,
  );
  feed.onChange = () => container.read(changePollerProvider).pollNow();
  await tester.pumpAndSettle();
  return TestApp(router, kv, feed, container, tester);
}
