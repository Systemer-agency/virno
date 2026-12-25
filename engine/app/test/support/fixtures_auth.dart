// Fixtures of users, sessions and login.
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import 'fake_rpc.dart';

const baseId = 'demo-tov-pryklad-7f3a';

/// The server address of `pumpApp` when the store has none saved: the key of
/// everything the client remembers.
const testServer = ServerConfig.defaultUrl;
const annaId = '0192f000-0000-7000-8000-0000000000f1';
const olegId = '0192f000-0000-7000-8000-0000000000f2';
const systemUserId = '00000000-0000-8000-8000-000000000001';

JsonMap userJson(
  String id,
  String name, {
  String position = '',
  bool hasPassword = false,
  bool disabled = false,
  int version = 1,
  String kind = 'PERSON',
}) => {
  'id': id,
  'name': name,
  'position': position,
  'kind': kind,
  'hasPassword': hasPassword,
  'disabled': disabled,
  'version': version,
  'createdAt': '2026-10-01T08:00:00Z',
  'lastLoginAt': '2026-10-30T08:00:00Z',
};

JsonMap sessionJson(
  String userId,
  String name, {
  String baseName = 'ТОВ «Приклад Трейд»',
}) => {
  'id': 'sess-$userId',
  'base': {'id': baseId, 'name': baseName},
  'user': {'id': userId, 'name': name, 'hasPassword': false},
  'since': '2026-10-30T08:00:00.000Z',
};

JsonMap loginJson(String userId, String name) => {
  'token': '$baseId.secret-$userId',
  'session': sessionJson(userId, name),
};

/// The registry of one database, as `infobase.list` returns it (there is no
/// current database: the server keeps none).
final registryJson = <String, Object?>{
  'bases': [
    {'id': baseId, 'name': 'ТОВ «Приклад Трейд»'},
  ],
};

RpcException auth1007([
  String kind = 'NOT_LOGGED_IN',
  String? reason,
  String? by,
]) => RpcException(
  code: RpcErrorCode.auth,
  message: 'Вхід не виконано. Увійдіть у базу',
  data: {
    'kind': kind,
    'reason': ?reason,
    if (by != null) 'by': {'name': by},
  },
);

/// `serverAdmin` of `auth.status.get`: the server administrator password is set
/// in the service database.
const JsonMap serverAdminSet = {'passwordSet': true, 'source': 'CATALOG'};

/// The first start on this computer: no password yet, this client sets it.
const JsonMap serverAdminFirstStart = {
  'passwordSet': false,
  'canSetFirst': true,
};

/// An operator's server without the password: nobody here can set it.
const JsonMap serverAdminUnavailable = {
  'passwordSet': false,
  'canSetFirst': false,
};

/// Answers the server administrator methods with the password «admin123»:
/// `server.journal.list` (the check of the dialog) and
/// `server.adminPassword.set`; [also] adds more methods that need it, with
/// their answers.
FakeRpc withServerAdmin(FakeRpc rpc, {Map<String, Object?> also = const {}}) {
  void check(JsonMap p) {
    if (p['serverPassword'] != 'admin123') {
      throw const RpcException(
        code: RpcErrorCode.auth,
        message: 'Неправильний пароль адміністратора програми',
        data: {'kind': 'FORBIDDEN', 'reason': 'SERVER_PASSWORD'},
      );
    }
  }

  rpc
    ..on('server.journal.list', (p) {
      check(p);
      return {'items': <Object?>[], 'nextBefore': null};
    })
    ..on('server.adminPassword.set', (_) => {'ok': true});
  for (final e in also.entries) {
    final previous = rpc.handlerOf(e.key);
    rpc.on(e.key, (p) async {
      check(p);
      return previous == null ? e.value : await previous(p);
    });
  }
  return rpc;
}

/// A server that lists neither its databases nor their users before the login
/// (`auth.status.get {loginByName: true}`): `auth.name.login` lets «Олег
/// Петренко» with «secret1» into «Приклад Трейд»; with [change], the
/// administrator gave him that password, and he sets his own first. The program
/// administrator («admin123») reads the databases with `infobase.listAll`.
FakeRpc withLoginByName(
  FakeRpc rpc, {
  bool change = false,
  bool signedIn = false,
}) {
  final server = withServerAdmin(
    withAuth(rpc, serverAdmin: serverAdminSet, network: true),
    also: {'infobase.listAll': registryJson},
  );
  final status = server.handlerOf('auth.status.get')!;
  final list = server.handlerOf('infobase.list')!;
  final logout = server.handlerOf('auth.logout')!;
  var inside = signedIn;
  var changed = !change;
  RpcException hidden(String method) => RpcException(
    code: RpcErrorCode.auth,
    message: 'Цей сервер не показує баз і людей до входу',
    data: {'kind': 'FORBIDDEN', 'reason': 'LOGIN_BY_NAME', 'method': method},
  );
  JsonMap enter() {
    inside = true;
    return loginJson(olegId, 'Олег Петренко');
  }

  return server
    ..on(
      'auth.status.get',
      (p) async => {
        ...(await status(p))! as JsonMap,
        'loginByName': true,
        'lastBase': null,
        'authenticated': inside,
        if (inside) 'session': sessionJson(olegId, 'Олег Петренко'),
      },
    )
    ..on(
      'infobase.list',
      (p) => inside ? list(p) : throw hidden('infobase.list'),
    )
    ..on('auth.user.list', (_) => throw hidden('auth.user.list'))
    ..on('auth.name.login', (p) {
      final known =
          p['base'].toString().toLowerCase().contains('приклад трейд') &&
          p['user'].toString().toLowerCase() == 'олег петренко' &&
          p['password'] == 'secret1';
      if (!known) {
        throw const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка перевірки даних',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'password',
                'message': "Неправильна назва бази, ім'я або пароль",
              },
            ],
          },
        );
      }
      if (!changed) {
        throw const RpcException(
          code: RpcErrorCode.businessRule,
          message: 'Адміністратор бази просить задати свій пароль',
          data: {
            'kind': 'PASSWORD_CHANGE_REQUIRED',
            'baseId': baseId,
            'userId': olegId,
          },
        );
      }
      return enter();
    })
    ..on('auth.password.set', (_) {
      changed = true;
      return enter();
    })
    ..on('auth.logout', (p) {
      inside = false;
      return logout(p);
    });
}

/// A server with users. [rpc] gets `auth.status.get` (signed in as [signedIn]
/// or not; [serverAdmin] is its `serverAdmin`), `auth.user.list` with Анна (no
/// password) and Олег (with a password), `auth.login` that checks Олег's
/// password «secret1» and rejects Анна for having none (`PASSWORD_NOT_SET`),
/// and `auth.password.set` that gives Анна her first password. [network] makes
/// it a network server (the stand): the client is not local, the administrator
/// of the database gives the first password (`canSetFirstPassword: false`) and
/// no report is taken before the login (`bugReportWithoutLogin: false`).
FakeRpc withAuth(
  FakeRpc rpc, {
  String? signedIn,
  bool needsFirstUser = false,
  String baseName = 'ТОВ «Приклад Трейд»',
  JsonMap? serverAdmin,
  bool network = false,
}) {
  var current = signedIn;
  var annaHasPassword = false;
  String nameOf(String id) => id == annaId ? 'Анна Коваль' : 'Олег Петренко';
  return rpc
    ..on(
      'auth.status.get',
      (_) => {
        'mode': 'required',
        'authenticated': current != null,
        if (current != null)
          'session': sessionJson(
            current!,
            nameOf(current!),
            baseName: baseName,
          ),
        'lastBase': baseId,
        'network': {'enabled': false, 'local': !network},
        'serverAdmin': ?serverAdmin,
        'bugReportWithoutLogin': !network,
      },
    )
    ..onValue('infobase.list', registryJson)
    ..on(
      'auth.user.list',
      (_) => {
        'base': {'id': baseId, 'name': 'ТОВ «Приклад Трейд»'},
        'needsFirstUser': needsFirstUser,
        'canSetFirstPassword': !network,
        'users': needsFirstUser
            ? <JsonMap>[]
            : [
                userJson(
                  annaId,
                  'Анна Коваль',
                  position: 'головний бухгалтер',
                  hasPassword: annaHasPassword,
                ),
                userJson(olegId, 'Олег Петренко', hasPassword: true),
              ],
      },
    )
    ..on('auth.password.set', (p) {
      final id = p['userId'].toString();
      if (id != annaId || annaHasPassword) {
        throw const RpcException(
          code: RpcErrorCode.businessRule,
          message: 'Пароль уже задано: увійдіть з ним',
          data: {'kind': 'PASSWORD_ALREADY_SET'},
        );
      }
      annaHasPassword = true;
      current = id;
      return loginJson(id, nameOf(id));
    })
    ..on('auth.login', (p) {
      final id = p['userId'].toString();
      if (id == annaId && !annaHasPassword) {
        throw const RpcException(
          code: RpcErrorCode.businessRule,
          message: 'Задайте пароль, щоб увійти',
          data: {'kind': 'PASSWORD_NOT_SET'},
        );
      }
      if (id == olegId && p['password'] != 'secret1') {
        throw const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка перевірки даних',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'password', 'message': 'Неправильний пароль'},
            ],
          },
        );
      }
      current = id;
      return loginJson(id, nameOf(id));
    })
    ..on('auth.firstUser.create', (p) {
      current = annaId;
      return loginJson(annaId, p['name'].toString());
    })
    ..on('auth.logout', (_) {
      current = null;
      return {'ok': true};
    });
}
