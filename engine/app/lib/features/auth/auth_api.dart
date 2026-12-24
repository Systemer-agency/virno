import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import 'auth_models.dart';

export 'auth_models.dart';

/// Login, sessions, users and network access.
class AuthApi {
  const AuthApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, [JsonMap? params]) async =>
      asJsonMap(await rpc.call(method, params), method);

  /// `auth.status.get`: the session of the token sent with the call.
  Future<AuthStatus> status() async =>
      AuthStatus.fromJson(await _map('auth.status.get'));

  /// `auth.user.list {baseId}`: the active users of a database for the login
  /// screen; it opens the database on the server (migrations, a backup).
  Future<AuthUsers> users(String baseId) async =>
      AuthUsers.fromJson(await _map('auth.user.list', {'baseId': baseId}));

  /// `auth.firstUser.create`: the first user of a database without users, with
  /// the password of the server administrator.
  Future<AuthSession> setup({
    required String baseId,
    required String name,
    String? position,
    String? password,
    String? serverPassword,
  }) async => AuthSession.fromJson(
    await _map('auth.firstUser.create', {
      'baseId': baseId,
      'name': name,
      if (position != null && position.isNotEmpty) 'position': position,
      if (password != null && password.isNotEmpty) 'password': password,
      'serverPassword': ?serverPassword,
    }),
  );

  /// `auth.password.set`: sets the first password of a user who has none and
  /// signs them in immediately («Задайте пароль, щоб увійти»). With
  /// [currentPassword], it sets the user's own password when the administrator
  /// asked them to change the one the administrator gave
  /// (`PASSWORD_CHANGE_REQUIRED`).
  Future<AuthSession> setFirstPassword({
    required String baseId,
    required String userId,
    required String password,
    String? currentPassword,
  }) async => AuthSession.fromJson(
    await _map('auth.password.set', {
      'baseId': baseId,
      'userId': userId,
      'password': password,
      'currentPassword': ?currentPassword,
    }),
  );

  /// `server.adminPassword.set`: sets the password of the server administrator,
  /// either the first one at the first start or a new one with the current one
  /// ([serverPassword]).
  Future<void> setServerPassword({
    required String password,
    String? serverPassword,
  }) => rpc.call('server.adminPassword.set', {
    'password': password,
    'serverPassword': ?serverPassword,
  });

  /// `server.journal.list`: the journal of server actions, newest first;
  /// [before] is the `nextBefore` of the previous page.
  Future<ServerJournalPage> serverJournal({
    required String serverPassword,
    int? limit,
    int? before,
  }) async => ServerJournalPage.fromJson(
    await _map('server.journal.list', {
      'serverPassword': serverPassword,
      'limit': ?limit,
      'before': ?before,
    }),
  );

  Future<AuthSession> login({
    required String baseId,
    required String userId,
    String? password,
  }) async => AuthSession.fromJson(
    await _map('auth.login', {
      'baseId': baseId,
      'userId': userId,
      if (password != null && password.isNotEmpty) 'password': password,
    }),
  );

  /// `auth.name.login`: the login with the typed names of the database and of
  /// the user, on a server that lists neither ([AuthStatus.loginByName]).
  Future<AuthSession> loginByName({
    required String base,
    required String user,
    required String password,
  }) async => AuthSession.fromJson(
    await _map('auth.name.login', {
      'base': base,
      'user': user,
      'password': password,
    }),
  );

  Future<void> logout() => rpc.call('auth.logout');

  /// `session.list`: the sessions of the current database.
  Future<List<SessionRow>> sessions() async => [
    for (final s in asJsonList(await rpc.call('session.list'), 'session.list'))
      if (s is Map) SessionRow.fromJson(asJsonMap(s)),
  ];

  Future<void> endSession(String id) => rpc.call('session.end', {'id': id});

  Future<NetworkSettings> networkGet() async =>
      NetworkSettings.fromJson(await _map('server.network.get'));

  /// `server.network.set` with the password of the server administrator;
  /// returns `restartRequired`.
  Future<bool> networkSet({
    required bool enabled,
    List<String>? hostnames,
    int? idleHours,
    String? serverPassword,
  }) async => JsonReader(
    await _map('server.network.set', {
      'enabled': enabled,
      'hostnames': ?hostnames,
      'idleHours': ?idleHours,
      'serverPassword': ?serverPassword,
    }),
  ).boolOr('restartRequired', true);

  /// `server.shutdown {force}`.
  Future<void> shutdown({bool force = false}) =>
      rpc.call('server.shutdown', {if (force) 'force': true});

  // --- users ---------------------------------------------------------------

  Future<List<UserInfo>> userList({bool includeDisabled = false}) async => [
    for (final u in asJsonList(
      await rpc.call('user.list', {'includeDisabled': includeDisabled}),
      'user.list',
    ))
      if (u is Map) UserInfo.fromJson(asJsonMap(u)),
  ];

  /// `user.create`: a user (a human; an AI agent is not a user) with their role
  /// codes [roles]. The server creates no user without them (`[]` makes a user
  /// without rights).
  Future<UserInfo> userCreate({
    required String name,
    String? position,
    String? password,
    bool? mustChangePassword,
    required List<String> roles,
  }) async => UserInfo.fromJson(
    await _map('user.create', {
      'name': name,
      if (position != null && position.isNotEmpty) 'position': position,
      if (password != null && password.isNotEmpty) 'password': password,
      'mustChangePassword': ?mustChangePassword,
      'roles': roles,
    }),
  );

  Future<UserInfo> userUpdate({
    required String id,
    required int version,
    String? name,
    String? position,
  }) async => UserInfo.fromJson(
    await _map('user.update', {
      'id': id,
      'version': version,
      'name': ?name,
      'position': ?position,
    }),
  );

  /// `user.setPassword` (a password is never removed, because a user without
  /// one cannot sign in). [mustChangePassword] is for another user's password:
  /// they set their own at first login.
  Future<void> userSetPassword({
    required String id,
    String? password,
    String? currentPassword,
    bool? mustChangePassword,
  }) => rpc.call('user.setPassword', {
    'id': id,
    if (password != null && password.isNotEmpty) 'password': password,
    if (currentPassword != null && currentPassword.isNotEmpty)
      'currentPassword': currentPassword,
    'mustChangePassword': ?mustChangePassword,
  });

  Future<UserInfo> userDisable(String id) async =>
      UserInfo.fromJson(await _map('user.disable', {'id': id}));

  Future<UserInfo> userEnable(String id) async =>
      UserInfo.fromJson(await _map('user.enable', {'id': id}));
}

final authApiProvider = Provider<AuthApi>(
  (ref) => AuthApi(ref.watch(rpcProvider)),
);
