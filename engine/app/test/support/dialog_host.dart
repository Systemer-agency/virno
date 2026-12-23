// A bare host for tests of one dialog or one panel of a feature: the app's
// theme and Ukrainian locale in a desktop-sized window, the fake server, and
// the result of the dialog once it closes. Tests reach the dialog through its
// harness (`ScreenHarness(tester)`).
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/core/ui/focus_action_guard.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/l10n/app_localizations.dart';
import 'package:oblik/core/theme/app_theme.dart';

import 'fake_rpc.dart';
import 'test_theme.dart';

/// What a dialog opened by [openDialog] answered.
class DialogAnswer<T> {
  bool _closed = false;
  T? _value;

  /// Whether the dialog has closed (by a button, Esc or Ctrl+Enter).
  bool get closed => _closed;

  /// The result of a closed dialog (`null` if it was dismissed).
  T? get value => _value;
}

/// Pumps an empty page with [rpc] as the server and opens the dialog of
/// [show] (a `show…` call or `showAppDialog`) over it.
Future<DialogAnswer<T>> openDialog<T>(
  WidgetTester tester,
  Future<T?> Function(BuildContext context) show, {
  FakeRpc? rpc,
  Size window = const Size(1600, 1000),
  List<Override> overrides = const [],
  List<ClientModule>? modules,
}) async {
  late BuildContext host;
  await pumpHost(
    tester,
    Builder(
      builder: (context) {
        host = context;
        return const SizedBox.expand();
      },
    ),
    rpc: rpc,
    window: window,
    overrides: overrides,
    modules: modules,
  );
  final answer = DialogAnswer<T>();
  unawaited(
    show(host).then((v) {
      answer
        .._closed = true
        .._value = v;
    }),
  );
  await tester.pumpAndSettle();
  return answer;
}

/// Pumps [body] on a page of the app's theme and locale with [rpc] as the
/// server (an empty one by default) and the client modules of
/// `lib/modules.dart` (or [modules]).
Future<void> pumpHost(
  WidgetTester tester,
  Widget body, {
  FakeRpc? rpc,
  Size window = const Size(1600, 1000),
  List<Override> overrides = const [],
  List<ClientModule>? modules,
}) async {
  await initializeDateFormatting('uk_UA');
  // As main.dart: the engine's late «focus» the keeper noted is dropped.
  FocusActionGuard.install(tester.binding.platformDispatcher);
  addTearDown(FocusActionGuard.reset);
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ProviderScope(
      retry: (_, _) => null,
      overrides: [
        rpcProvider.overrideWithValue(rpc ?? FakeRpc()),
        clientModulesProvider.overrideWithValue(modules ?? clientModules),
        ...overrides,
      ],
      child: MaterialApp(
        theme: AppTheme.of(testThemeVariant),
        locale: const Locale('uk', 'UA'),
        supportedLocales: const [Locale('uk', 'UA')],
        localizationsDelegates: appLocalizationsDelegates,
        // The input mode, as at the root of the app: a test finger
        // (`Harness.touch`) switches the key hints to the touch ones.
        builder: (context, child) => InputModeScope(child: child!),
        home: Scaffold(body: body),
      ),
    ),
  );
  await tester.pumpAndSettle();
}
