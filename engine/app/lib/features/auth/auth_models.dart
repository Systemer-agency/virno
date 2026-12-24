import '../../core/format/plural.dart';
import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/wire_enum.dart';

/// A database's `{id, name}`.
class BaseRef {
  const BaseRef({required this.id, required this.name});

  factory BaseRef.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BaseRef(id: r.stringOr('id', ''), name: r.stringOr('name', ''));
  }

  final String id;
  final String name;
}

/// The user of a session (`session.user`).
class SessionUser {
  const SessionUser({
    required this.id,
    required this.name,
    this.hasPassword = false,
    this.position = '',
  });

  factory SessionUser.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SessionUser(
      id: r.stringOr('id', ''),
      name: r.stringOr('name', ''),
      hasPassword: r.boolOr('hasPassword', false),
      position: r.stringOr('position', ''),
    );
  }

  final String id;
  final String name;
  final bool hasPassword;
  final String position;
}

/// `session` of `auth.login`, `auth.firstUser.create`, `auth.status.get`.
class SessionInfo {
  const SessionInfo({
    required this.id,
    required this.base,
    required this.user,
    this.since = '',
  });

  factory SessionInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SessionInfo(
      id: r.stringOr('id', ''),
      base: BaseRef.fromJson(r.mapOr('base')),
      user: SessionUser.fromJson(r.mapOr('user')),
      since: r.stringOr('since', ''),
    );
  }

  final String id;
  final BaseRef base;
  final SessionUser user;
  final String since;
}

/// `{token, session}`: a signed-in session of one database.
class AuthSession {
  const AuthSession({
    required this.baseId,
    required this.token,
    required this.session,
    this.metaHash,
  });

  factory AuthSession.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final session = SessionInfo.fromJson(r.mapOr('session'));
    final token = r.stringOr('token', '');
    return AuthSession(
      baseId: session.base.id.isNotEmpty ? session.base.id : _baseOf(token),
      token: token,
      session: session,
      metaHash: r.optString('metaHash'),
    );
  }

  /// `<baseId>.<secret>` → `baseId`.
  static String _baseOf(String token) {
    final dot = token.lastIndexOf('.');
    return dot <= 0 ? '' : token.substring(0, dot);
  }

  final String baseId;
  final String token;
  final SessionInfo session;

  /// The server's `metaHash` for this user: metadata stored under the same hash
  /// is read from the store immediately, without a call. `null` if the server
  /// did not send it (the first `changes.since` will).
  final String? metaHash;
}

/// The server administrator (`auth.status.get` → `serverAdmin`): not a person
/// or a database user, but the password for server actions (a new database, its
/// first user, a database nobody can enter, network access, the server
/// journal).
class ServerAdminStatus {
  const ServerAdminStatus({
    required this.passwordSet,
    this.source,
    this.setAt,
    this.canSetFirst = false,
  });

  factory ServerAdminStatus.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ServerAdminStatus(
      passwordSet: r.boolOr('passwordSet', false),
      source: Source.parse(r.optString('source')),
      setAt: r.optString('setAt'),
      canSetFirst: r.boolOr('canSetFirst', false),
    );
  }

  /// The password is set: the actions of the server ask for it.
  final bool passwordSet;

  /// Where the password comes from (`serverAdmin.source`); `null` if it is not
  /// set yet.
  final Source? source;

  /// When it was set in the service database (UTC).
  final String? setAt;

  /// Whether this client may set the first password now (the first start of the
  /// program on this computer).
  final bool canSetFirst;

  /// No password and nobody here may set it: the operator of the server
  /// sets it (`serve --data-dir` without the variable).
  bool get unavailable => !passwordSet && !canSetFirst;

  /// The password comes from the server environment and is read-only.
  bool get fixedByEnvironment => source == Source.environment;
}

/// `auth.status.get`.
class AuthStatus {
  const AuthStatus({
    required this.mode,
    required this.authenticated,
    this.session,
    this.lastBase,
    this.networkEnabled = false,
    this.local = true,
    this.serverAdmin,
    this.bugReportWithoutLogin = false,
    this.loginByName = false,
    this.extensions = const {},
  });

  factory AuthStatus.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final session = r.optMap('session');
    final network = JsonReader(r.mapOr('network'));
    final last = r['lastBase'];
    final admin = r.optMap('serverAdmin');
    final extensions = r.optMap('extensions');
    return AuthStatus(
      mode: r.stringOr('mode', 'required'),
      authenticated: r.boolOr('authenticated', false),
      session: session == null ? null : SessionInfo.fromJson(session),
      lastBase: last is Map
          ? JsonReader(asJsonMap(last)).optString('id')
          : last?.toString(),
      networkEnabled: network.boolOr('enabled', false),
      local: network.boolOr('local', true),
      serverAdmin: admin == null ? null : ServerAdminStatus.fromJson(admin),
      bugReportWithoutLogin: r.boolOr('bugReportWithoutLogin', false),
      loginByName: r.boolOr('loginByName', false),
      extensions: {
        if (extensions != null)
          for (final e in extensions.entries)
            if (e.value is Map) e.key: asJsonMap(e.value),
      },
    );
  }

  /// What the extensions running on the server tell the client about
  /// themselves, by their codes (`auth.status.get` → `extensions`). The modules
  /// of an edition that know them read it ([extension]); empty if there are
  /// none.
  final Map<String, JsonMap> extensions;

  /// What the server extension [code] tells about itself, or `null` if it is
  /// not running on this server.
  JsonMap? extension(String code) => extensions[code];

  /// Whether the server accepts a problem report from this client before the
  /// login: true for this computer of `ledgerd app`. A network server (the
  /// stand) accepts it only after the login, so its login screen offers no
  /// report and says the report is sent after the login.
  final bool bugReportWithoutLogin;

  /// The server shows neither its databases nor their users before the login:
  /// the login screen asks for their names (`auth.name.login`).
  final bool loginByName;

  /// The server administrator, or `null` for a server older than it (its
  /// actions ask for no password).
  final ServerAdminStatus? serverAdmin;

  /// `required` (the app mode, `serve --auth required`) or `optional`
  /// (`serve --auth optional`: a call without a token runs as «Система»).
  final String mode;
  final bool authenticated;
  final SessionInfo? session;

  /// The database anyone entered last on this server (the latest `lastOpenedAt`
  /// of the registry): only a fallback for a client that remembers no database.
  final String? lastBase;
  final bool networkEnabled;

  /// The client runs on the computer of the program (a loopback address).
  final bool local;

  bool get optional => mode == 'optional';
}

/// A database user (`user.list`, `auth.user.list`).
class UserInfo {
  const UserInfo({
    required this.id,
    required this.name,
    this.position = '',
    this.kind = UserKind.person,
    this.hasPassword = false,
    this.mustChangePassword = false,
    this.disabled = false,
    this.version = 1,
    this.createdAt,
    this.lastLoginAt,
  });

  factory UserInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return UserInfo(
      id: r.stringOr('id', ''),
      name: r.stringOr('name', ''),
      position: r.stringOr('position', ''),
      kind: UserKind.parse(r.optString('kind')) ?? UserKind.person,
      hasPassword: r.boolOr('hasPassword', false),
      mustChangePassword: r.boolOr('mustChangePassword', false),
      disabled: r.boolOr('disabled', false),
      version: r.intOr('version', 1),
      createdAt: r.optString('createdAt'),
      lastLoginAt: r.optString('lastLoginAt'),
    );
  }

  final String id;
  final String name;
  final String position;

  /// A user or the service user «Система». An AI agent is not a user: it acts
  /// on behalf of the user who issued its token.
  final UserKind kind;
  final bool hasPassword;

  /// Whether the administrator asked the user to set their own password at
  /// first login (`user.create {mustChangePassword}`).
  final bool mustChangePassword;
  final bool disabled;
  final int version;
  final String? createdAt;
  final String? lastLoginAt;

  bool get isSystem => kind == UserKind.system;

  /// «Анна Коваль — головний бухгалтер».
  String get display => position.isEmpty ? name : '$name — $position';
}

/// `auth.user.list {baseId}`.
class AuthUsers {
  const AuthUsers({
    required this.base,
    required this.needsFirstUser,
    required this.users,
    this.canSetFirstPassword = true,
  });

  factory AuthUsers.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AuthUsers(
      base: BaseRef.fromJson(r.mapOr('base')),
      needsFirstUser: r.boolOr('needsFirstUser', false),
      users: [for (final u in r.mapList('users')) UserInfo.fromJson(u)],
      // An older server says nothing, so the user tries and the server answers.
      canSetFirstPassword: r.boolOr('canSetFirstPassword', true),
    );
  }

  final BaseRef base;
  final bool needsFirstUser;
  final List<UserInfo> users;

  /// Whether a user without a password sets it here themselves: only on this
  /// computer in `ledgerd app`. On a network server the database administrator
  /// sets it (otherwise a stranger who picks the name first would take over the
  /// account).
  final bool canSetFirstPassword;
}

/// What a session is busy with or edits (`session.list`).
class SessionActivity {
  const SessionActivity({required this.label, this.mode = 'view'});

  final String label;
  final String mode;
}

/// A row of «Хто працює» (`session.list`).
class SessionRow {
  const SessionRow({
    required this.id,
    required this.userId,
    required this.userName,
    this.since = '',
    this.lastSeenAt = '',
    this.peer = '',
    this.agent = '',
    this.self = false,
    this.editing = const [],
  });

  factory SessionRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final user = JsonReader(r.mapOr('user'));
    return SessionRow(
      id: r.stringOr('id', ''),
      userId: user.stringOr('id', ''),
      userName: user.stringOr('name', ''),
      since: r.stringOr('since', ''),
      lastSeenAt: r.stringOr('lastSeenAt', ''),
      peer: r.stringOr('peer', ''),
      agent: r.stringOr('agent', ''),
      self: r.boolOr('self', false),
      editing: [
        for (final e in r.mapList('editing'))
          SessionActivity(
            label: JsonReader(e).stringOr('label', ''),
            mode: JsonReader(e).stringOr('mode', 'view'),
          ),
      ],
    );
  }

  final String id;
  final String userId;
  final String userName;
  final String since;
  final String lastSeenAt;

  /// `local` (this computer) or the IP address.
  final String peer;
  final String agent;

  /// The session of this client.
  final bool self;
  final List<SessionActivity> editing;

  /// «цей комп'ютер» / IP.
  String get computer =>
      peer.isEmpty || peer == 'local' ? 'цей комп\'ютер' : peer;

  /// «Зараз»: «редагує Реалізація РН-12; переглядає Контрагент: ТОВ «Альфа»».
  /// The server tells no long operation of a session.
  String get now => [
    for (final e in editing)
      '${e.mode == 'edit' ? 'редагує' : 'переглядає'} ${e.label}',
  ].join('; ');
}

/// `server.network.get`.
class NetworkSettings {
  const NetworkSettings({
    required this.enabled,
    this.active = false,
    this.bind = '',
    this.port,
    this.addresses = const [],
    this.hostnames = const [],
    this.idleHours = 12,
    this.restartRequired = false,
    this.usersWithoutPassword = 0,
    this.local,
    this.fixedByEnvironment = const {},
  });

  factory NetworkSettings.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final local = r['local'];
    final fixed = r['fixedByEnvironment'];
    return NetworkSettings(
      enabled: r.boolOr('enabled', false),
      active: r.boolOr('active', false),
      bind: r.stringOr('bind', ''),
      port: r.optInt('port'),
      addresses: r.stringList('addresses'),
      hostnames: r.stringList('hostnames'),
      idleHours: r.intOr('idleHours', 12),
      restartRequired: r.boolOr('restartRequired', false),
      usersWithoutPassword: r.intOr('usersWithoutPassword', 0),
      local: local is bool ? local : null,
      fixedByEnvironment: {
        if (fixed is List)
          for (final f in fixed)
            if (f is Map && f['field'] is String && f['variable'] is String)
              f['field'] as String: f['variable'] as String,
      },
    );
  }

  final bool enabled;

  /// Whether the server is listening on the network right now.
  final bool active;
  final String bind;
  final int? port;

  /// `http://192.168.1.10:17380/` for the colleagues.
  final List<String> addresses;
  final List<String> hostnames;
  final int idleHours;
  final bool restartRequired;
  final int usersWithoutPassword;

  /// Whether this client may change the settings (the program's own computer);
  /// `null` if the server did not say (then `auth.status.get` tells).
  final bool? local;

  /// The settings given by server environment variables: the field of
  /// `server.network.set` → the variable (`enabled` → `OBLIK_NETWORK`). The
  /// interface shows them read-only with the variable.
  final Map<String, String> fixedByEnvironment;
}

/// The outcome of a server action (`JournalRow.outcome`): the server describes
/// the codes in words, not as a list; in the API it is the Dart name in
/// UPPER_SNAKE_CASE (`DONE`, `REFUSED`).
enum ServerJournalOutcome { done, refused }

/// A row of the server action journal (`server.journal.list`): a database
/// created, copied, deleted, reset or restored; a first user; network access;
/// the server administrator's password; rejected wrong-password attempts.
class ServerJournalRow {
  const ServerJournalRow({
    required this.id,
    required this.at,
    required this.action,
    required this.outcome,
    this.via = 'RPC',
    this.peer,
    this.baseId,
    this.baseName,
    this.userName,
    this.details,
  });

  factory ServerJournalRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final user = r.optMap('user');
    final details = r['details'];
    return ServerJournalRow(
      id: r.intOr('id', 0),
      at: r.stringOr('at', ''),
      action: r.stringOr('action', ''),
      outcome:
          parseWire(ServerJournalOutcome.values, r.optString('outcome')) ??
          ServerJournalOutcome.done,
      via: r.stringOr('via', 'RPC'),
      peer: r.optString('peer'),
      baseId: r.optString('baseId'),
      baseName: r.optString('baseName'),
      userName: user == null ? null : JsonReader(user).optString('name'),
      details: details is Map ? asJsonMap(details) : null,
    );
  }

  final int id;

  /// When (UTC, RFC 3339).
  final String at;

  /// `BASE_CREATED`, `BASE_DELETED`, `ADMIN_PASSWORD_SET` …
  final String action;

  final ServerJournalOutcome outcome;

  /// `RPC`, `CONSOLE` or `START`.
  final String via;

  /// `local` for this computer, else the address of the caller.
  final String? peer;
  final String? baseId;
  final String? baseName;

  /// The database user whose session the caller had.
  final String? userName;
  final JsonMap? details;

  bool get refused => outcome == ServerJournalOutcome.refused;

  /// Whether the row is months the server left to the accountant after an
  /// update of the program (`BASE_RECLOSED` with the reason, not `FAILED`): the
  /// usual course of things, not a rejection. Rows of 0.16.0 recorded it as
  /// `REFUSED` without `did`.
  bool get monthsLeft {
    if (action != ServerJournalAction.baseReclosed.wire) return false;
    final reason = details?['reason']?.toString() ?? '';
    return reason.isNotEmpty && details?['did'] != 'FAILED';
  }

  /// The label, such as «Створено базу»; a rejection says why: «Перегляд
  /// журналу серверних дій — неправильний пароль адміністратора програми».
  String get actionLabel {
    final label =
        serverActionLabels[ServerJournalAction.parse(action)] ??
        action.toLowerCase().replaceAll('_', ' ');
    final reason = refused ? (details?['reason'])?.toString() : null;
    if (action == ServerJournalAction.baseReclosed.wire) {
      return _reclosedLabel(label);
    }
    // A database that was not upgraded after startup shows the server's reason.
    if (reason != null && action == ServerJournalAction.baseUpgraded.wire) {
      return '$label — $reason';
    }
    return switch (reason) {
      'SERVER_PASSWORD' =>
        '$label — неправильний пароль адміністратора програми',
      'LOCAL_ONLY' => '$label — не з комп\'ютера програми',
      _ => label,
    };
  }

  /// «Перезакрито місяці після оновлення програми: 19 місяців»; the months left
  /// are listed with the reason (the accountant changed them, or a norm has the
  /// accountant's own version): «… — травень 2025: дані за травень 2025 змінено
  /// …».
  String _reclosedLabel(String label) {
    final months = details?['months'];
    final n = months is List ? months.length : 0;
    final done = n > 0
        ? '$label: ${counted(n, 'місяць', 'місяці', 'місяців')}'
        : label;
    final reason = details?['reason']?.toString();
    if (reason == null || reason.isEmpty) return done;
    final org = details?['orgName']?.toString() ?? '';
    final who = org.isEmpty ? '' : '$org, ';
    if (details?['did'] == 'FAILED') {
      return n > 0
          ? '$done; далі місяць не закрито — $who$reason'
          : 'Місяці не перезакрито — $who$reason';
    }
    return n > 0
        ? '$done; решту лишено бухгалтерові — $who$reason'
        : 'Місяці лишено бухгалтерові — $who$reason';
  }

  /// «Виконано» / «Лишено бухгалтерові» / «Відмовлено».
  String get outcomeLabel => monthsLeft
      ? 'Лишено бухгалтерові'
      : refused
      ? 'Відмовлено'
      : 'Виконано';

  /// Who did it: the database user, the console, the server startup or the
  /// address.
  String get who {
    final where = switch (via) {
      'CONSOLE' => 'консоль сервера',
      'START' => 'запуск сервера',
      _ =>
        peer == null || peer!.isEmpty || peer == 'local'
            ? 'цей комп\'ютер'
            : peer!,
    };
    final name = userName;
    if (details?['serverAdmin'] == true) {
      return 'адміністратор програми · $where';
    }
    return name == null || name.isEmpty ? where : '$name · $where';
  }
}

/// Server journal actions by their codes.
const serverActionLabels = <ServerJournalAction, String>{
  ServerJournalAction.baseCreated: 'Створено базу',
  ServerJournalAction.baseCopied: 'Скопійовано базу',
  ServerJournalAction.baseDeleted: 'Видалено базу',
  ServerJournalAction.baseRestored: 'Відновлено базу з копії',
  ServerJournalAction.baseAdopted: 'Додано базу з копії',
  ServerJournalAction.catalogRebuilt: 'Перелік баз зібрано з файлів',
  ServerJournalAction.catalogTransferred:
      'Перелік баз перенесено зі старої версії',
  ServerJournalAction.networkChanged: 'Змінено мережевий доступ',
  ServerJournalAction.baseReset: 'Скинуто базу',
  ServerJournalAction.firstUserCreated: 'Створено першого користувача бази',
  ServerJournalAction.adminPasswordSet: 'Задано пароль адміністратора програми',
  ServerJournalAction.userPasswordSet: 'Задано пароль користувача з консолі',
  ServerJournalAction.bugTokensChanged:
      'Змінено токени повідомлень про проблему',
  ServerJournalAction.journalRead: 'Перегляд журналу серверних дій',
  ServerJournalAction.basesListed: 'Перегляд переліку всіх баз',
  ServerJournalAction.baseUpgraded: 'Оновлено базу до версії програми',
  ServerJournalAction.baseReclosed:
      'Перезакрито місяці після оновлення програми',
  ServerJournalAction.signingKeysRotated: 'Замінено ключі підпису',
  ServerJournalAction.referenceDataChanged:
      'Завантажено або застосовано довідкові дані',
};

/// A page of `server.journal.list`. [nextBefore] is the `before` of the older
/// page, or `null` if this is the last one.
class ServerJournalPage {
  const ServerJournalPage({required this.items, this.nextBefore});

  factory ServerJournalPage.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ServerJournalPage(
      items: [for (final i in r.mapList('items')) ServerJournalRow.fromJson(i)],
      nextBefore: r.optInt('nextBefore'),
    );
  }

  final List<ServerJournalRow> items;
  final int? nextBefore;
}
