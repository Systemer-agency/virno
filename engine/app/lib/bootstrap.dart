import 'dart:async';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart' show BrowserContextMenu;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:go_router/go_router.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';

import 'app.dart';
import 'core/config/server_config.dart';
import 'core/diagnostics/client_diagnostics.dart';
import 'core/diagnostics/ui_events.dart';
import 'core/diagnostics/diagnostics_store.dart';
import 'core/local_backend/local_backend.dart';
import 'core/modules/active_modules.dart';
import 'core/modules/client_module.dart';
import 'core/portable/portable.dart';
import 'core/providers.dart';
import 'core/rpc/local_token.dart';
import 'core/rpc/user_input.dart';
import 'core/storage/artifact_store.dart';
import 'core/storage/key_value_store.dart';
import 'core/theme/late_fonts.dart';
import 'core/ui/catalog_card.dart';
import 'core/ui/focus_action_guard.dart';
import 'core/ui/semantics_focus_keeper.dart';
import 'core/ui/typed_ahead.dart';
import 'features/catalogs/catalog_item_dialog/catalog_item_dialog.dart';
import 'features/documents/documents_routes.dart';
import 'shell/app_shell/shell_slots.dart';
import 'shell/local_backend_error/local_backend_error.dart';
import 'shell/place_actions/place_slots.dart';

/// Starts the client with the client [modules]: `main.dart` passes
/// `clientModules` of `lib/modules.dart`; the entry point of another
/// edition passes its own list.
Future<void> runOblik({required List<ClientModule> modules}) async {
  WidgetsFlutterBinding.ensureInitialized();
  // Before anything else, remove from the address bar the local clients' access
  // token that the program opened this page with (`core/rpc/local_token.dart`).
  final pageToken = pageLocalToken;
  await _ownMenusOnly();
  _enableSemanticsForTests();
  // Errors are remembered for «Повідомити про проблему» (Ctrl+Shift+B).
  ClientDiagnostics.instance.installErrorHandlers();
  // In a browser the calls outlive a reload of the page, and the report tells
  // how long the page loaded.
  if (sessionDiagnosticsStore() case final store?) {
    ClientDiagnostics.instance.attachStore(store);
  }
  unawaited(
    WidgetsBinding.instance.waitUntilFirstFrameRasterized.then(
      (_) => ClientDiagnostics.instance.noteFirstFrame(navigationTiming()),
    ),
  );
  // The fonts the first screen does not need come after it.
  unawaited(
    WidgetsBinding.instance.waitUntilFirstFrameRasterized.then(
      (_) => LateFonts.load(),
    ),
  );
  // Calls made while nobody touches the keyboard or the mouse do not keep
  // the session alive.
  UserInputClock.instance.install();
  // Record how the page was opened before the login removes the parameters from
  // the address (`core/diagnostics/ui_events.dart`).
  UiEvents.instance.noteLanding(Uri.base);
  Intl.defaultLocale = 'uk_UA';
  await initializeDateFormatting('uk_UA');
  final portable = await _portable();
  KeyValueStore? store;
  final ArtifactStore artifacts;
  if (portable case final Portable p) {
    // A portable copy keeps everything in its own data folder and nothing in
    // the OS user's folders (`core/portable`).
    final (settings, kept) = await openPortableStores(p);
    store = settings;
    artifacts = kept;
  } else {
    try {
      store = await SharedPreferencesStore.open();
      // Kept for the tabs of this origin opened later (a bookmark, a reload).
      if (ServerConfig.embedded && pageToken != null) {
        await store.setString(StoreKeys.localToken, pageToken);
      }
    } on Object {
      // Storage unavailable (e.g. private browsing): run with in-memory settings.
      store = null;
    }
    // The artifacts of the server between sessions: IndexedDB in a browser, a
    // file in the data folder on Linux and Windows.
    artifacts = await openArtifactStore();
  }
  final local = !ServerConfig.desktop
      ? null
      : portable is Portable
      ? LocalBackendController.portable(portable.dataDir)
      : LocalBackendController();
  await _start(store, artifacts, local, modules);
}

/// The portable mode of this executable. If the configuration cannot be read,
/// this is shown with «Спробувати знову» until it is fixed or removed, because
/// the window must not silently keep the data elsewhere (`core/portable`).
Future<PortableLookup> _portable() async {
  var portable = findPortable();
  while (portable is PortableBroken) {
    final again = Completer<void>();
    runApp(
      LocalBackendError(
        title: 'Програма не запустилась',
        failure: LocalBackendFailed(portable.reason),
        onRetry: () async {
          if (!again.isCompleted) again.complete();
        },
      ),
    );
    await again.future;
    portable = findPortable();
  }
  return portable;
}

/// Runs the client. A desktop build with no remote server saved starts its
/// local `ledgerd` first; when that fails, the window shows why and offers
/// to retry (`core/local_backend`).
Future<void> _start(
  KeyValueStore? store,
  ArtifactStore artifacts,
  LocalBackendController? local,
  List<ClientModule> modules,
) async {
  if (local != null && store?.getString(StoreKeys.serverUrl) == null) {
    final started = await local.ensureStarted();
    if (started is LocalBackendFailed) {
      runApp(
        LocalBackendError(
          failure: started,
          onRetry: () => _start(store, artifacts, local, modules),
        ),
      );
      return;
    }
  }
  runApp(
    clientApp(
      modules: modules,
      // Only the environment of this start: browser or desktop storage and the
      // local server. A test supplies its own (a memory store, a fake server).
      // Every other provider of the start belongs in [startOverrides]
      // (test/architecture/shared_start_test.dart).
      overrides: [
        if (store != null) keyValueStoreProvider.overrideWithValue(store),
        artifactStoreProvider.overrideWithValue(artifacts),
        if (local != null) localBackendProvider.overrideWithValue(local),
      ],
    ),
  );
}

/// The client inside its provider scope. Every start builds it here
/// ([runOblik], `pumpApp` in widget tests (`test/support/test_app.dart`) and
/// `pumpLiveApp` in tests on a real build
/// (`integration_test/support/live_app.dart`)), so a provider that a start
/// needs reaches the tests too. A start's [overrides] come after
/// [startOverrides] and set up its environment: the storage, the server, the
/// fakes of a test.
Widget clientApp({
  required List<ClientModule> modules,
  List<Override> overrides = const [],
}) {
  // `context.push` (opening a document from a journal) changes the address bar
  // too: a reload keeps the document open and the browser «Назад» matches the
  // form's «←». This is set here rather than in [runOblik] so that tests see
  // the addresses of pages pushed over a journal as the browser does: the
  // browser «Назад» over a module's panel compares against them
  // (`LeaveGuards.onExit`).
  GoRouter.optionURLReflectsImperativeAPIs = true;
  // Keys typed right after the key that opens a form (Ins and a date straight
  // away) wait for the form.
  TypedWhileLoading.watch();
  return ProviderScope(
    retry: _noRetry,
    observers: [FailedRequests.instance],
    overrides: [...startOverrides(modules), ...overrides],
    child: const OblikApp(),
  );
}

/// The provider overrides of every start, whatever it runs on: the features
/// plugged into `core` (the pickers open catalog cards of `features/catalogs`
/// for «Створити» and Ctrl+Shift+F4, a reference opens its document) and the
/// client [modules] of the entry point.
///
/// The modules' additions to the shell are checked here, before the first
/// frame. A dock or a top bar action with a key that the program already uses,
/// or two with the same key, raise a [StateError] at startup instead of letting
/// one silently win (`ShellContributions.of`). The actions beside the places in
/// forms are checked the same way (`PlaceContributions.check`).
List<Override> startOverrides(List<ClientModule> modules) {
  final active = ActiveModules(modules);
  ShellContributions.of(active);
  PlaceContributions.check(active);
  return [
    catalogCardOpenerProvider.overrideWithValue(openCatalogCard),
    documentOpenerProvider.overrideWithValue(openDocumentForm),
    clientModulesProvider.overrideWithValue(modules),
  ];
}

/// The web client shows only its own menus: the right button opens the menu of
/// the clicked place (a cell, a row, a page title: `MenuClick`) or Flutter's
/// text field menu (Вирізати / Копіювати / Вставити / Виділити все,
/// `core/l10n/`), never the browser menu beside or before it. Where the app has
/// no menu, the right button does nothing. Otherwise the browser menu would
/// open on press and take the release, so the app menu would appear late, after
/// the browser menu closed, or never. The entry point of every edition starts
/// here ([runOblik]), so every web client has this. Content that a frame of
/// another page shows (an attachment's PDF in its `iframe`) keeps the browser
/// menu, because it is not the app's page.
Future<void> _ownMenusOnly() async {
  if (!kIsWeb) return;
  try {
    await BrowserContextMenu.disableContextMenu();
  } on Object {
    // An engine without the channel: the browser menu stays.
  }
}

/// Turns on the semantics tree for a test run:
/// `--dart-define=OBLIK_SEMANTICS=true` or `?semantics=1` in the address
/// (before `#`). The web build then writes the identifiers into the page as
/// `flt-semantics-identifier` for Playwright (the harness of the browser
/// sessions). Off by default, because a live semantics tree slows the web
/// client down.
void _enableSemanticsForTests() {
  const flag = bool.fromEnvironment('OBLIK_SEMANTICS');
  if (flag || Uri.base.queryParameters['semantics'] == '1') {
    // The handle is never disposed: semantics stay on for the life of
    // the app.
    SemanticsBinding.instance.ensureSemantics();
  }
  // A screen reader turns the semantics tree on by itself: the keeper
  // listens always and acts only on its elements.
  SemanticsFocusKeeper.install();
  // The engine's late «focus this node» of a focus the framework already
  // has, noted by the keeper, is dropped (`FocusActionGuard`).
  FocusActionGuard.install(WidgetsBinding.instance.platformDispatcher);
}

/// Riverpod does not retry a failed provider: the RPC transport has already
/// retried the call by itself (up to 3 times in about 3.5 s after a lost answer
/// or 1009), so what fails here is shown with a «Повторити» button.
/// [FailedRequests] remembers such providers, and the shell requests them again
/// when the poll reports «сервер міг змінитися»: the first answer after the
/// server was unreachable, or a different build.
Duration? _noRetry(int retryCount, Object error) => null;
