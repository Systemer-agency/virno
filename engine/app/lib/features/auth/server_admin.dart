import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/providers.dart';
import '../../core/rpc/rpc_exception.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import 'auth_controller.dart';
import 'auth_models.dart';
import 'server_password_dialog/server_password_dialog.dart';

/// The server administrator as the client sees it: not a person or a database
/// user, but the password for server actions (a new database, its first user, a
/// database nobody can sign in to, network access, the server journal). The
/// server keeps no «signed in as the administrator of the server» state: every
/// such call carries `serverPassword`. The client keeps the password the user
/// entered in memory only ([serverAdminProvider]) while they work with the
/// databases, and asks for it when an action needs it ([serverPasswordFor]),
/// never as a step of signing in: on the login screen only its list of
/// databases asks for it, for a new database, a reset or a deletion. A login or
/// logout forgets it.
class ServerAdminSession extends Notifier<String?> {
  @override
  String? build() {
    // After a switch to another user or database, or after a logout, the
    // password is asked for again.
    ref.watch(authProvider.select((a) => (a.phase, a.session?.id)));
    return null;
  }

  /// The password the server accepted.
  void enter(String password) => state = password;

  /// «Вийти з режиму адміністратора програми»; also after the server
  /// refused the password kept.
  void leave() => state = null;
}

/// The server administrator password entered in this client; `null` if none was
/// entered.
final serverAdminProvider = NotifierProvider<ServerAdminSession, String?>(
  ServerAdminSession.new,
);

/// `serverAdmin` of the server from `auth.status.get`; `null` for an older
/// server without a server administrator (no password is asked).
final serverAdminStatusProvider = Provider<ServerAdminStatus?>(
  (ref) => ref.watch(authProvider.select((a) => a.status?.serverAdmin)),
);

/// `error.data.reason` of a 1007.
String? refusalReason(Object? error) {
  if (error is! RpcException || !error.isAuth) return null;
  final data = error.data;
  return data is Map ? data['reason']?.toString() : null;
}

/// 1007 `SERVER_PASSWORD`: the server administrator password is missing or
/// wrong.
bool isServerPasswordRefusal(Object? error) =>
    refusalReason(error) == 'SERVER_PASSWORD';

/// 1007 `SERVER_PASSWORD_NOT_SET`: nobody set it yet.
bool isServerPasswordNotSet(Object? error) =>
    refusalReason(error) == 'SERVER_PASSWORD_NOT_SET';

/// Where a user running the program on their own computer reads how to reset a
/// forgotten password (the console commands, «ЗАБУЛИ ПАРОЛЬ» in the README of
/// the archive): the screens name the place, not the command.
const forgottenPasswordPlace =
    'у файлі README.txt у теці програми, розділ «Забули пароль»';

/// Why a server action cannot be done here, or `null` if it can (the password
/// is set, or this client may set the first one). The texts are those of the
/// server's rejection (`SERVER_PASSWORD_NOT_SET`). With the program on
/// somebody's computer, the first password is set in the program's own window,
/// not in a page opened by the address (which has no access token of the
/// computer) or on another computer; on a server, its operator sets it.
final serverActionRefusalProvider = Provider<String?>((ref) {
  final status = ref.watch(serverAdminStatusProvider);
  if (status == null || !status.unavailable) return null;
  final program = ref.watch(
    systemInfoProvider.select((i) => i.value?.isAppMode ?? false),
  );
  return program
      ? 'Пароль адміністратора програми ще не задано. Перший раз його '
            'задають на комп\'ютері, де встановлено chekchek: запустіть там '
            'програму ще раз — вона сама відкриє потрібну сторінку'
      : 'Пароль адміністратора програми ще не задано. Його задає оператор '
            'сервера: змінною оточення OBLIK_SERVER_ADMIN_PASSWORD або '
            'командою «ledgerd server set-admin-password» на машині сервера';
});

/// Returns the server administrator password for [action] («Нова база»,
/// «Мережевий доступ»): the one entered earlier, or else the one typed into a
/// dialog that asks for it and checks it on the server. Returns `null` if
/// cancelled, and `''` for an older server without a server administrator,
/// which has no password to ask for.
Future<String?> serverPasswordFor(
  BuildContext context,
  WidgetRef ref, {
  required String action,
}) async {
  if (ref.read(serverAdminStatusProvider) == null) return '';
  final held = ref.read(serverAdminProvider);
  if (held != null) return held;
  final admin = ref.read(serverAdminProvider.notifier);
  final entered = await showAppDialog<String>(
    context,
    builder: (_) => ServerPasswordDialog(action: action),
  );
  if (entered != null) admin.enter(entered);
  return entered;
}

/// Runs the server action [call] with the server administrator password
/// ([serverPasswordFor]); returns `null` if cancelled. If the server rejects
/// the stored password (it was changed meanwhile), the client forgets it and
/// asks once more.
Future<T?> withServerPassword<T>(
  BuildContext context,
  WidgetRef ref, {
  required String action,
  required Future<T> Function(String? serverPassword) call,
}) async {
  for (var attempt = 0; ; attempt++) {
    final password = await serverPasswordFor(context, ref, action: action);
    if (password == null) return null;
    try {
      return await call(password.isEmpty ? null : password);
    } on RpcException catch (e) {
      if (!isServerPasswordRefusal(e) || attempt > 0 || !context.mounted) {
        rethrow;
      }
      ref.read(serverAdminProvider.notifier).leave();
    }
  }
}
