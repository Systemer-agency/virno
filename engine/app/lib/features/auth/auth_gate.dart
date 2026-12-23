import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../core/ui/async_view/async_view.dart';
import '../../shell/routes.dart';
import '../bases/bases_api.dart';
import '../../core/modules/active_modules.dart';
import 'auth_controller.dart';
import 'auth_slots.dart';

/// Guards the whole shell. Until `auth.status.get` answers, the client shows
/// «Вхід…» (no page asks the server anything before it knows the session);
/// without a session it goes to the login screen and returns to [location]
/// after the login. A server without users ([AuthPhase.open]) passes straight
/// through. A server served by a module's way into the program ([AuthEntry],
/// `auth.entry`) shows the screen of that entry instead of the login screen.
class AuthGate extends ConsumerStatefulWidget {
  const AuthGate({super.key, required this.location, required this.child});

  /// The location the user is on (or asked for).
  final Uri location;
  final Widget child;

  /// Pages that work without a session: «Можливості програми».
  static bool isPublic(Uri location) =>
      location.pathSegments.firstOrNull == 'help';

  @override
  ConsumerState<AuthGate> createState() => _AuthGateState();
}

class _AuthGateState extends ConsumerState<AuthGate> {
  bool _redirecting = false;

  /// Goes to the login screen after this frame, if the client is still signed
  /// out by then, and for the database it is signed out of at that point: a
  /// login in between (another database opened) keeps the page.
  void _toLogin() {
    if (_redirecting) return;
    _redirecting = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _redirecting = false;
      if (!mounted) return;
      final auth = ref.read(authProvider);
      if (auth.phase != AuthPhase.signedOut) return;
      // If a page has meanwhile gone to the login itself («Вийти й обрати іншу
      // базу» opens its list of the databases), its address stays.
      final now = GoRouter.maybeOf(context)
          ?.routerDelegate
          .currentConfiguration
          .uri
          .path;
      if (now == AppRoutes.login) return;
      final from = widget.location.toString();
      context.go(
        AppRoutes.loginPage(
          base: auth.baseId,
          from: from == AppRoutes.dashboard ? null : from,
        ),
      );
    });
  }

  /// Whether the registry of databases is known and empty, in which case the
  /// only screen is «Перший запуск» of the login screen (somebody else deleted
  /// the last database). A `null` registry means `ledgerd serve --db`: one
  /// database and no registry.
  ///
  /// Not true while the registry reloads: right after `infobase.create` it
  /// still holds the empty list while the new database is on its way.
  bool get _noBases {
    final registry = ref.watch(basesRegistryProvider);
    if (registry.isLoading) return false;
    return registry.value?.bases.isEmpty ?? false;
  }

  /// Goes to «Перший запуск» of the login screen; the program itself has no
  /// databases screen.
  void _toFirstRun() {
    if (_redirecting) return;
    _redirecting = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _redirecting = false;
      if (mounted) context.go(AppRoutes.login);
    });
  }

  @override
  Widget build(BuildContext context) {
    final auth = ref.watch(authProvider);
    final public = AuthGate.isPublic(widget.location);
    switch (auth.phase) {
      case AuthPhase.open || AuthPhase.signedIn:
        if (_noBases && !public) {
          _toFirstRun();
          return const Scaffold(
            key: Key('auth-no-bases'),
            body: LoadingIndicator(),
          );
        }
        return widget.child;
      case AuthPhase.checking:
        if (public) return widget.child;
        return const Scaffold(
          key: Key('auth-checking'),
          body: LoadingIndicator(label: 'Вхід…'),
        );
      case AuthPhase.signedOut:
        if (public) return widget.child;
        // A way into the program of a module instead of the login screen.
        if (auth.status case final status?) {
          final entry = entryOf(ref.watch(clientModulesProvider), status);
          if (entry != null) return entry.screen(context, auth);
        }
        _toLogin();
        return const Scaffold(
          key: Key('auth-redirect'),
          body: LoadingIndicator(label: 'Вхід…'),
        );
    }
  }
}
