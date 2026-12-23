// The client on a real build against a live `ledgerd`: the same harnesses as
// the widget tests (`test/harness_core/`), but with a real server. Its
// responses arrive in their own time, so a test waits for them with a condition
// ([LiveApp.waitUntil]) instead of using a fake RPC that responds immediately.
// `tool/e2e.sh` starts the server with a fresh demo database and passes its
// address as `LEDGER_URL`.
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:intl/intl.dart';
import 'package:oblik/bootstrap.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/router.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../test/harness_core/harness.dart';

/// The address of the live `ledgerd` (`--dart-define=LEDGER_URL=…`).
const ledgerUrl = String.fromEnvironment('LEDGER_URL');

/// The client settings shared by the tests of a run: the server address, and
/// the working period and organization, which stay once chosen.
final _store = MemoryKeyValueStore({StoreKeys.serverUrl: ledgerUrl});

/// The name of the user the run signs in as (the first user of the database).
const e2eUser = 'Тестувальник';

/// The id of [e2eUser] in the database that `tool/e2e.sh` creates (a demo
/// database lists its demo users too).
const e2eUserId = String.fromEnvironment('E2E_USER_ID');

/// The password of [e2eUser]: a login always requires one.
const e2ePassword = String.fromEnvironment(
  'E2E_PASSWORD',
  defaultValue: 'e2e-password',
);

/// The running client: its router and the harness of the screen.
class LiveApp {
  LiveApp(this.tester, this.router);

  final WidgetTester tester;
  final GoRouter router;

  ScreenHarness get screen => ScreenHarness(tester);

  /// The generic screens by name, as `TestApp` of the widget tests has.
  AppShellHarness get shell => screen.first(AppShellHarness.kind);
  DocumentFormHarness get documentForm =>
      screen.first(DocumentFormHarness.kind);
  DocumentJournalHarness get journal =>
      screen.first(DocumentJournalHarness.kind);
  CatalogListHarness get catalogList => screen.first(CatalogListHarness.kind);
  CatalogItemHarness get catalogItem => screen.first(CatalogItemHarness.kind);
  ReportViewerHarness get report => screen.first(ReportViewerHarness.kind);

  /// The address of the top-most page.
  String get location => router.state.uri.toString();

  /// Goes to [location] (`/documents?type=trade.sales_invoice`) as a link does.
  Future<void> go(String location) async {
    router.go(location);
    await screen.settle();
  }

  /// Pumps frames in real time until [ready] holds, and fails with [what] after
  /// [timeout]; used to wait for a server response, a page that loads or a list
  /// that fills.
  Future<void> waitUntil(
    bool Function() ready, {
    required String what,
    Duration timeout = const Duration(seconds: 30),
  }) async {
    final end = DateTime.now().add(timeout);
    while (true) {
      bool done;
      try {
        done = ready();
      } on HarnessFailure {
        done = false;
      }
      if (done) {
        await screen.settle();
        return;
      }
      if (DateTime.now().isAfter(end)) {
        throw HarnessFailure(
          'Не дочекалися за ${timeout.inSeconds} с: $what '
          '(адреса $location).',
        );
      }
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// Signs in when the client shows the login page: a database without users
  /// gets its first user [e2eUser]; in one with users, [e2eUser] ([e2eUserId])
  /// signs in with [e2ePassword]. Waits for the side menu either way.
  Future<void> signIn() async {
    await waitUntil(
      () => screen.has(AppShellHarness.kind) || screen.has(LoginHarness.kind),
      what: 'екран входу або меню розділів',
      timeout: const Duration(seconds: 60),
    );
    if (screen.has(LoginHarness.kind)) {
      final login = screen.first(LoginHarness.kind);
      if (login.has(FirstUserFieldsHarness.kind)) {
        final first = login.firstUserFields;
        await first.name.enterText(e2eUser);
        await first.submit();
      } else if (e2eUserId.isNotEmpty) {
        await login.logIn(e2eUserId, e2ePassword);
      } else {
        await login.submitButton.tap();
      }
    }
    await waitUntil(
      () => screen.has(AppShellHarness.kind) && screen.hasId('section:main'),
      what: 'меню розділів після входу',
      timeout: const Duration(seconds: 60),
    );
  }
}

/// Pumps the whole client at [location] against [ledgerUrl] and lets the
/// harness actions settle in real time ([HarnessSettle.live]).
Future<LiveApp> pumpLiveApp(
  WidgetTester tester, {
  String location = '/',
}) async {
  if (ledgerUrl.isEmpty) {
    throw StateError(
      'LEDGER_URL is not set: run through `tool/e2e.sh` '
      '(tool/e2e.sh linux / web).',
    );
  }
  HarnessSettle.live();
  // The taps of the tester are touches, but the desktop stays in the mouse mode
  // unless a test presses with `Harness.touch()`.
  InputModeScope.fingersSwitchMode = false;
  Intl.defaultLocale = 'uk_UA';
  await initializeDateFormatting('uk_UA');
  // The client modules of `lib/modules.dart`, as in main.dart.
  final router = createRouter(
    initialLocation: location,
    modules: ActiveModules(clientModules),
  );
  addTearDown(router.dispose);
  // Starts the app as runOblik does (`clientApp`), with the same providers and
  // the same observer of failed requests; the store and the router belong to
  // the run.
  await tester.pumpWidget(
    clientApp(
      modules: clientModules,
      overrides: [
        keyValueStoreProvider.overrideWithValue(_store),
        routerProvider.overrideWithValue(router),
      ],
    ),
  );
  final app = LiveApp(tester, router);
  await app.screen.settle();
  return app;
}
