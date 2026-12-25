// The login slot: a way into the program that a module of an edition provides
// on a server whose extension offers it (`auth.status.get` → `extensions`). The
// program itself adds none: without an addition, login is just the login
// screen.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/modules/active_modules.dart';
import '../../core/modules/client_module.dart';
import '../../core/modules/slot.dart';
import 'auth_controller.dart';
import 'auth_models.dart';

/// What the login does on a server an entry serves ([AuthEntry.start]).
sealed class AuthEntryStart {
  const AuthEntryStart();
}

/// Keeps the session the client holds (as if there were no entry).
final class AuthEntryKeep extends AuthEntryStart {
  const AuthEntryKeep();
}

/// A session [open] opens: the client forgets the one it holds and adopts this
/// one; a rejection (`RpcException`) shows the screen of the entry with its
/// message.
final class AuthEntryOpen extends AuthEntryStart {
  const AuthEntryOpen(this.open);

  final Future<AuthSession> Function() open;
}

/// The screen of the entry ([AuthEntry.screen]) instead of the login.
final class AuthEntryScreen extends AuthEntryStart {
  const AuthEntryScreen();
}

/// What the entry is given ([AuthEntry.start]).
final class AuthEntryCall {
  const AuthEntryCall({
    required this.status,
    required this.holding,
    required this.ref,
    this.ended,
  });

  /// The server's current `auth.status.get` response.
  final AuthStatus status;

  /// Whether the token the client holds is a live session on the server.
  final bool holding;

  /// Why the client's session has just ended, or `null` if the client is
  /// starting.
  final String? ended;

  /// The providers of the client (the store, the address of the server,
  /// the transport of the calls).
  final Ref ref;
}

/// A way into the program besides the login screen: a module of an edition adds
/// it ([authEntry]) for the servers of its extension ([serves]). The login asks
/// it when the client starts and when a session ends ([start]); while the
/// client is signed out, the gate shows [screen] instead of the login screen.
/// [AuthController.enterWith] opens a session chosen on that screen.
final class AuthEntry {
  const AuthEntry({
    required this.id,
    required this.serves,
    required this.start,
    required this.screen,
  });

  /// Unique among the entries: `[a-z][a-z0-9_]*`.
  final String id;

  /// Whether this entry serves the server of [status].
  final bool Function(AuthStatus status) serves;

  final AuthEntryStart Function(AuthEntryCall call) start;

  /// What the signed-out client shows ([AuthState.message] says why).
  final Widget Function(BuildContext context, AuthState auth) screen;
}

/// The ways into the program the modules add.
const authEntry = Slot<AuthEntry>('auth.entry');

/// The entry of the compiled [modules] that serves the server of [status]
/// (whether a module is shown now does not matter, because login comes before
/// it), otherwise [page] if it does (the entry page of the server,
/// `entry_page/entry_page.dart`); `null` if there is none, which means the
/// login screen.
AuthEntry? entryOf(
  List<ClientModule> modules,
  AuthStatus status, {
  AuthEntry? page,
}) {
  for (final e in ActiveModules(modules).of(authEntry)) {
    if (e.serves(status)) return e;
  }
  return page != null && page.serves(status) ? page : null;
}
