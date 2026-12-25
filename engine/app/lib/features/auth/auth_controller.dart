import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/config/server_config.dart';
import '../../core/models/notification.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/modules/active_modules.dart';
import '../../core/storage/key_value_store.dart';
import 'auth_api.dart';
import 'auth_slots.dart';

/// Where the client is with the login.
enum AuthPhase {
  /// `auth.status.get` has not answered yet.
  checking,

  /// No login is needed: a server without users (an older version), the
  /// development server with `--auth optional`, or an unreachable server (the
  /// pages show that themselves).
  open,

  /// A session of [AuthState.session] is active.
  signedIn,

  /// The login screen is due.
  signedOut,
}

class AuthState {
  const AuthState({
    required this.phase,
    this.status,
    this.session,
    this.baseId,
    this.message,
  });

  const AuthState.checking() : this(phase: AuthPhase.checking);

  final AuthPhase phase;

  /// The last `auth.status.get` (`null` from a server without it).
  final AuthStatus? status;

  /// The session while [AuthPhase.signedIn].
  final SessionInfo? session;

  /// The database to sign in to (the login screen preselects it).
  final String? baseId;

  /// Why the login screen is shown again («Ваш сеанс завершила …»).
  final String? message;

  SessionUser? get user => session?.user;
  bool get signedIn => phase == AuthPhase.signedIn;

  /// Whether this client runs on the computer of the program.
  bool get local => status?.local ?? true;

  /// Whether the server currently accepts a problem report: always when no
  /// login is required (there is a session, or the server has no login), and on
  /// the login screen only if the server says so
  /// ([AuthStatus.bugReportWithoutLogin]). «Повідомити про проблему» is offered
  /// only then; the client does not guess for the server.
  bool get reportAccepted =>
      phase != AuthPhase.signedOut || (status?.bugReportWithoutLogin ?? false);
}

/// Store keys for the login (the token per database, the last database of this
/// client, the last user of each database and the names they sign in with). On the client, a database is the
/// pair (server address, base id), and everything the client remembers is keyed
/// by the server address, so database `abc` of one server never mixes with
/// database `abc` of another. [server] is the normalised address of the server
/// (`serverUrlProvider`).
abstract final class AuthStoreKeys {
  static String lastBase(String server) => 'auth.lastBase@$server';
  static String token(String server, String baseId) =>
      'auth.token.$baseId@$server';
  static String lastUser(String server, String baseId) =>
      'auth.lastUser.$baseId@$server';
  static String baseName(String server, String baseId) =>
      'auth.baseName.$baseId@$server';
  static String userName(String server, String baseId) =>
      'auth.userName.$baseId@$server';
  static String recentBases(String server) => 'auth.recentBases@$server';

  /// The keys without the server address of the older clients: read
  /// once as a fallback and moved under the keyed ones, so the update does
  /// not log anybody out.
  static const legacyLastBase = 'auth.lastBase';
  static String legacyToken(String baseId) => 'auth.token.$baseId';
  static String legacyLastUser(String baseId) => 'auth.lastUser.$baseId';
}

/// Whether [server] is this computer (`127.0.0.1`, `localhost`, `[::1]`):
/// the local `ledgerd` an older client talked to by default.
bool isLocalServer(Uri server) {
  final host = server.host.toLowerCase();
  return host == 'localhost' ||
      host == '::1' ||
      host == '[::1]' ||
      host.startsWith('127.');
}

/// What the client still owes the session it is leaving, such as «Нещодавні»
/// entries for opened documents that are not written yet. «Вийти» and
/// «Відкрити» another database wait for it, at most [SessionLeave.wait], before
/// the session ends; after that a write would go nowhere or to another user or
/// database.
final sessionLeaveProvider = Provider<SessionLeave>((ref) => SessionLeave());

class SessionLeave {
  /// The longest «Вийти» waits for what is owed, so that an unreachable server
  /// does not hold the user up.
  static const wait = Duration(seconds: 2);

  final _hooks = <Future<void>? Function()>[];

  /// Adds [hook], which returns a write still owed, or `null` if there is none.
  /// Returns a function that removes it.
  void Function() add(Future<void>? Function() hook) {
    _hooks.add(hook);
    return () => _hooks.remove(hook);
  }

  /// What is owed at the moment, or `null` if nothing is (the session ends
  /// immediately).
  Future<void>? owed() {
    final owed = [
      for (final hook in [..._hooks]) ?hook(),
    ];
    if (owed.isEmpty) return null;
    return Future.wait([for (final f in owed) f.catchError((Object _) {})])
        .timeout(wait, onTimeout: () => const []);
  }
}

/// A database this client has signed in to, and the user's name there.
typedef RecentBase = ({String id, String base, String user});

/// How many databases [AuthController.recentBases] keeps.
const maxRecentBases = 10;

/// The client's login state and its transitions: the check at startup with the
/// stored token, login, logout, another database, and the loss of the session
/// (a 1007 that ends it, from any call, including the `changes.since` poll). A
/// 1007 that only rejects the call (`FORBIDDEN`, `WRONG_BASE`) leaves the
/// session as it is: the page shows the rejection.
class AuthController extends Notifier<AuthState> {
  StreamSubscription<AuthLost>? _lost;
  bool _rechecked = false;

  /// The session token of [AuthState.session] while [AuthPhase.signedIn];
  /// `null` if there is none or the client is leaving it for another database
  /// ([enterBase]). The client's session ends only on a 1007 that ends the
  /// session and comes from a call made with this token ([_onAuthLost]).
  String? _sessionToken;

  AuthApi get _api => ref.read(authApiProvider);
  KeyValueStore get _store => ref.read(keyValueStoreProvider);

  /// The address of the server the client talks to: the key for everything it
  /// remembers.
  String get _server => ref.read(serverUrlProvider).toString();

  /// The user who last pressed «Вийти» in this window ([logout]), or `null` if
  /// nobody has since startup. The page they were on does not belong to the
  /// next user.
  String? get leftBy => _leftBy;
  String? _leftBy;

  /// The database this client last opened on its server (the server has no
  /// «current base»), or `null` if none yet.
  String? get lastBase =>
      _read(AuthStoreKeys.lastBase(_server), AuthStoreKeys.legacyLastBase);

  /// The user who signed in to [baseId] of this server last.
  String? lastUser(String baseId) => _read(
    AuthStoreKeys.lastUser(_server, baseId),
    AuthStoreKeys.legacyLastUser(baseId),
  );

  /// The names of [baseId] and of the user who signed in to it last, for the
  /// login by name ([AuthStatus.loginByName]): only the password is typed
  /// again. A name is empty if this client does not know it.
  ({String base, String user}) lastNames(String baseId) => (
    base: _store.getString(AuthStoreKeys.baseName(_server, baseId)) ?? '',
    user: _store.getString(AuthStoreKeys.userName(_server, baseId)) ?? '',
  );

  /// The databases this client has signed in to on this server, with the
  /// user's name in each, the latest first: what the login by name offers. The
  /// server names no database before the login, so this is the client's own
  /// memory.
  List<RecentBase> get recentBases {
    final stored = _store.getString(AuthStoreKeys.recentBases(_server));
    if (stored != null) return _recentFrom(stored);
    // A client that signed in before this list existed remembers one.
    final id = lastBase;
    if (id == null) return const [];
    final names = lastNames(id);
    if (names.base.isEmpty) return const [];
    return [(id: id, base: names.base, user: names.user)];
  }

  static List<RecentBase> _recentFrom(String stored) {
    final Object? json;
    try {
      json = jsonDecode(stored);
    } on FormatException {
      return const [];
    }
    if (json is! List) return const [];
    return [
      for (final entry in json)
        if (entry case {
          'id': final String id,
          'base': final String base,
          'user': final String user,
        })
          (id: id, base: base, user: user),
    ];
  }

  Future<void> _keepRecent(Iterable<RecentBase> bases) => _store.setString(
    AuthStoreKeys.recentBases(_server),
    jsonEncode([
      for (final b in bases) {'id': b.id, 'base': b.base, 'user': b.user},
    ]),
  );

  /// A deleted database leaves [recentBases].
  Future<void> forgetRecentBase(String baseId) =>
      _keepRecent(recentBases.where((b) => b.id != baseId));

  String? _token(String baseId) => _read(
    AuthStoreKeys.token(_server, baseId),
    AuthStoreKeys.legacyToken(baseId),
  );

  /// Whether the keys an older client stored without the server address belong
  /// to this client's server. They do only for the server it talked to by
  /// default: the one that served the page (embedded web client: the browser
  /// storage is per origin anyway) or the local `ledgerd` of this computer. For
  /// any other address they stay where they are: a token of the local server
  /// must not move to the first server the client talks to.
  bool get _ownsLegacyKeys {
    if (ServerConfig.embedded) return true;
    return isLocalServer(ref.read(serverUrlProvider));
  }

  /// The value under [key]. A value an older client stored under [legacy]
  /// (without the server address) moves to [key] the first time it is read, on
  /// the server those keys belong to ([_ownsLegacyKeys]).
  String? _read(String key, String legacy) {
    final value = _store.getString(key);
    if (value != null) return value;
    if (!_ownsLegacyKeys) return null;
    final old = _store.getString(legacy);
    if (old == null) return null;
    unawaited(_store.setString(key, old));
    unawaited(_store.remove(legacy));
    return old;
  }

  /// Forgets [key] and its [legacy] twin, so the fallback of [_read] does
  /// not bring the value back.
  Future<void> _drop(String key, String legacy) async {
    await _store.remove(key);
    if (_ownsLegacyKeys) await _store.remove(legacy);
  }

  @override
  AuthState build() {
    final rpc = ref.watch(rpcProvider);
    if (rpc is AuthTransport) {
      _lost = (rpc as AuthTransport).authLost.listen(_onAuthLost);
    }
    ref.onDispose(() => unawaited(_lost?.cancel()));
    unawaited(Future<void>.microtask(check));
    return const AuthState.checking();
  }

  /// `auth.status.get` with the stored token; without a valid session, shows
  /// the login screen. A password is always asked: a user without one is never
  /// signed in silently but sets one on the login screen («Задайте пароль, щоб
  /// увійти»).
  Future<void> check() async {
    final holder = ref.read(sessionTokenProvider);
    final lastBase = this.lastBase;
    if (holder.value == null && lastBase != null) {
      holder.value = _token(lastBase);
    }
    final AuthStatus status;
    try {
      status = await _api.status();
    } on RpcException {
      // If the server has no users (method not found) or is not reachable, the
      // client works without a login; a later 1007 checks again.
      state = const AuthState(phase: AuthPhase.open);
      return;
    }
    final session = status.session;
    final entry = _entryOf(status);
    if (entry != null) {
      // A module of an edition may provide its own way into the program
      // (`auth.entry`): the session it opens, its screen, or the session the
      // client holds.
      final start = entry.start(
        AuthEntryCall(
          status: status,
          holding: status.authenticated && session != null,
          ref: ref,
        ),
      );
      switch (start) {
        case AuthEntryKeep():
          break;
        case AuthEntryOpen(:final open):
          if (holder.value != null) await _forgetToken(lastBase);
          await _openBy(open, status);
          return;
        case AuthEntryScreen():
          if (holder.value != null) await _forgetToken(lastBase);
          state = AuthState(phase: AuthPhase.signedOut, status: status);
          return;
      }
    }
    if (status.authenticated && session != null) {
      _remember(session, holder.value);
      _sessionToken = holder.value;
      state = AuthState(
        phase: AuthPhase.signedIn,
        status: status,
        session: session,
        baseId: session.base.id,
      );
      return;
    }
    if (holder.value != null) await _forgetToken(lastBase);
    if (status.optional) {
      state = AuthState(phase: AuthPhase.open, status: status);
      return;
    }
    // The database this client remembers wins; the server's `lastBase` (the
    // database anyone entered last) is only a fallback for a new client.
    final base = lastBase ?? status.lastBase;
    state = AuthState(phase: AuthPhase.signedOut, status: status, baseId: base);
  }

  /// Reads `auth.status.get` again, keeping the rest of the state, because what
  /// the server says about its administrator has changed (the first password
  /// was set).
  Future<void> refreshStatus() async {
    final AuthStatus status;
    try {
      status = await _api.status();
    } on RpcException {
      return;
    }
    final s = state;
    state = AuthState(
      phase: s.phase,
      status: status,
      session: s.session,
      baseId: s.baseId,
      message: s.message,
    );
  }

  /// Makes [s] the session of the client (after `auth.login`,
  /// `auth.firstUser.create`, `infobase.create {firstUser}`).
  void adopt(AuthSession s, {AuthStatus? status}) {
    // If this user's metaHash differs from the one the metadata was read under,
    // reads the metadata again with ifNoneMatch.
    if (ref.read(metadataStateProvider).follow(s.metaHash)) {
      ref
        ..invalidate(systemInfoProvider)
        ..invalidate(metaModelProvider)
        ..invalidate(accountsProvider);
    }
    ref.read(sessionTokenProvider).value = s.token;
    _remember(s.session, s.token);
    _sessionToken = s.token;
    // Whoever pressed «Вийти» earlier is no longer the last one to have worked
    // here: when this session ends, its page belongs to this user.
    _leftBy = null;
    state = AuthState(
      phase: AuthPhase.signedIn,
      status: status ?? state.status,
      session: s.session,
      baseId: s.baseId,
    );
  }

  void _remember(SessionInfo session, String? token) {
    final base = session.base.id;
    if (base.isEmpty) return;
    final server = _server;
    // Read before «the last database» below becomes this one.
    final others = recentBases.where((b) => b.id != base).toList();
    unawaited(
      _keepRecent(
        [
          (id: base, base: session.base.name, user: session.user.name),
          ...others,
        ].take(maxRecentBases),
      ),
    );
    unawaited(_store.setString(AuthStoreKeys.lastBase(server), base));
    unawaited(
      _store.setString(AuthStoreKeys.lastUser(server, base), session.user.id),
    );
    unawaited(
      _store.setString(AuthStoreKeys.baseName(server, base), session.base.name),
    );
    unawaited(
      _store.setString(AuthStoreKeys.userName(server, base), session.user.name),
    );
    if (token != null && token.isNotEmpty) {
      unawaited(_store.setString(AuthStoreKeys.token(server, base), token));
    }
    // Removes the unkeyed values an older client stored without the server
    // address: they are now under the keyed names.
    if (_ownsLegacyKeys) {
      unawaited(_store.remove(AuthStoreKeys.legacyLastBase));
      unawaited(_store.remove(AuthStoreKeys.legacyLastUser(base)));
      unawaited(_store.remove(AuthStoreKeys.legacyToken(base)));
    }
  }

  Future<void> _forgetToken(String? baseId) async {
    ref.read(sessionTokenProvider).value = null;
    if (baseId == null) return;
    await _drop(
      AuthStoreKeys.token(_server, baseId),
      AuthStoreKeys.legacyToken(baseId),
    );
  }

  /// `auth.login`.
  Future<void> login({
    required String baseId,
    required String userId,
    String? password,
  }) async {
    final s = await _api.login(
      baseId: baseId,
      userId: userId,
      password: password,
    );
    adopt(s);
  }

  /// `auth.name.login`: the login with typed names. Returns whether the same
  /// person goes on in the same database of this window, so that the page they
  /// were on is theirs ([leftBy], [lastUser]).
  Future<bool> loginByName({
    required String base,
    required String user,
    required String password,
  }) => _goesOn(
    () => _api.loginByName(base: base, user: user, password: password),
  );

  /// The user's own password in place of the one the administrator gave, after
  /// [loginByName] answered `PASSWORD_CHANGE_REQUIRED`; returns the same.
  Future<bool> changeGivenPassword({
    required String baseId,
    required String userId,
    required String given,
    required String password,
  }) => _goesOn(
    () => _api.setFirstPassword(
      baseId: baseId,
      userId: userId,
      password: password,
      currentPassword: given,
    ),
  );

  /// Adopts the session [open] opens and compares it with who worked in this
  /// window before.
  Future<bool> _goesOn(Future<AuthSession> Function() open) async {
    final base = lastBase;
    final person = _leftBy ?? (base == null ? null : lastUser(base));
    final s = await open();
    adopt(s);
    return base == null ||
        (s.baseId == base && (person == null || person == s.session.user.id));
  }

  /// The [AuthEntry] that serves [status], this server's way into the program;
  /// `null` means the login screen.
  AuthEntry? _entryOf(AuthStatus status) =>
      entryOf(ref.read(clientModulesProvider), status);

  /// Enters with the session [open] opens, chosen on the screen of a way into
  /// the program ([AuthEntry.screen]): the session the client holds ends first.
  /// A rejection stays on that screen as its message.
  Future<void> enterWith(Future<AuthSession> Function() open) async {
    final current = state;
    if (current.signedIn) {
      _sessionToken = null;
      try {
        await _api.logout();
      } on RpcException {
        // Ending the old session is best effort.
      }
      await _forgetToken(current.session?.base.id);
    }
    final status = current.status;
    if (status == null) return;
    await _openBy(open, status);
  }

  /// Adopts the session [open] opens; on a rejection, the client is signed out
  /// with [why] or the rejection message (shown on the screen of the way into
  /// the program).
  Future<void> _openBy(
    Future<AuthSession> Function() open,
    AuthStatus status, {
    String? why,
  }) async {
    try {
      adopt(await open(), status: status);
    } on RpcException catch (e) {
      state = AuthState(
        phase: AuthPhase.signedOut,
        status: status,
        message: why ?? e.message,
      );
    }
  }

  /// `auth.firstUser.create`: the first user of a database, with the password
  /// of the server administrator.
  Future<void> setupFirstUser({
    required String baseId,
    required String name,
    String? position,
    String? password,
    String? serverPassword,
  }) async {
    final s = await _api.setup(
      baseId: baseId,
      name: name,
      position: position,
      password: password,
      serverPassword: serverPassword,
    );
    adopt(s);
  }

  /// `auth.password.set`: «Задайте пароль, щоб увійти» for a user without a
  /// password sets it and signs in; with [currentPassword], it sets the user's
  /// own password in place of the one the administrator gave.
  Future<void> setFirstPassword({
    required String baseId,
    required String userId,
    required String password,
    String? currentPassword,
  }) async {
    final s = await _api.setFirstPassword(
      baseId: baseId,
      userId: userId,
      password: password,
      currentPassword: currentPassword,
    );
    adopt(s);
  }

  /// «Вийти»: ends the session on the server and shows the login screen. The
  /// user who left stays the last user of the database: the login offers them
  /// and asks for their password. Their token is gone, so nobody is signed in
  /// silently.
  Future<void> logout() async {
    final owed = ref.read(sessionLeaveProvider).owed();
    if (owed != null) await owed;
    final base = state.session?.base.id ?? state.baseId;
    _leftBy = state.session?.user.id;
    _sessionToken = null;
    try {
      await _api.logout();
    } on RpcException {
      // The session may be gone already; the client forgets it anyway.
    }
    await _forgetToken(base);
    // Forgets this session's calls and rejections now and does not remember a
    // response still on its way, so the next user to sign in here gets none of
    // them in the screen context or a bug report (`core/session_epoch.dart`).
    ref.read(clientDiagnosticsProvider).newSession();
    state = AuthState(
      phase: AuthPhase.signedOut,
      status: state.status,
      baseId: base,
    );
  }

  /// «Відкрити» a database: the server has no current database, and every call
  /// uses the database of its token. Ends the session of the previous database
  /// and signs in to [baseId] with its stored token. Returns `false` if the
  /// login screen is needed (also for a database without users yet:
  /// `auth.user.list` says `needsFirstUser`, and the login screen asks for the
  /// first user).
  Future<bool> enterBase(String baseId) async {
    final current = state;
    if (current.phase == AuthPhase.checking) return true;
    if (current.signedIn && current.session?.base.id == baseId) return true;
    // What is owed to the session of the database being left goes to it first.
    final owed = current.baseId == baseId
        ? null
        : ref.read(sessionLeaveProvider).owed();
    if (owed != null) await owed;
    if (current.phase == AuthPhase.open) {
      // A server without login: only the choice of this client is kept.
      unawaited(_store.setString(AuthStoreKeys.lastBase(_server), baseId));
      state = AuthState(
        phase: AuthPhase.open,
        status: current.status,
        baseId: baseId,
      );
      return true;
    }
    if (current.signedIn) {
      // The client leaves this session itself, so a 1007 for calls still on
      // their way with its token, or for the calls the switch makes without a
      // token, is not a lost session (otherwise «Відкрити» another database
      // would show the login of the previous one, «Вхід не виконано. Увійдіть у
      // базу»).
      _sessionToken = null;
      try {
        await _api.logout();
      } on RpcException {
        // Ending the old session is best effort.
      }
      await _forgetToken(current.session?.base.id);
    }
    final holder = ref.read(sessionTokenProvider);
    holder.value = _token(baseId);
    if (holder.value != null) {
      try {
        final status = await _api.status();
        final session = status.session;
        if (status.authenticated && session?.base.id == baseId) {
          _remember(session!, holder.value);
          _sessionToken = holder.value;
          state = AuthState(
            phase: AuthPhase.signedIn,
            status: status,
            session: session,
            baseId: baseId,
          );
          return true;
        }
      } on RpcException {
        // Falls through to the login screen.
      }
      await _forgetToken(baseId);
    }
    state = AuthState(
      phase: AuthPhase.signedOut,
      status: current.status,
      baseId: baseId,
    );
    return false;
  }

  /// Called when the signed-in user's name changes («Користувачі»).
  void renamed(String name) {
    final s = state.session;
    if (s == null) return;
    state = AuthState(
      phase: state.phase,
      status: state.status,
      baseId: state.baseId,
      session: SessionInfo(
        id: s.id,
        base: s.base,
        since: s.since,
        user: SessionUser(
          id: s.user.id,
          name: name,
          hasPassword: s.user.hasPassword,
          position: s.user.position,
        ),
      ),
    );
  }

  /// Called when the signed-in user sets or removes their own password.
  void passwordChanged({required bool hasPassword}) {
    final s = state.session;
    if (s == null) return;
    state = AuthState(
      phase: state.phase,
      status: state.status,
      baseId: state.baseId,
      session: SessionInfo(
        id: s.id,
        base: s.base,
        since: s.since,
        user: SessionUser(
          id: s.user.id,
          name: s.user.name,
          hasPassword: hasPassword,
          position: s.user.position,
        ),
      ),
    );
  }

  void _onAuthLost(AuthLost lost) {
    // A refusal of one call is not the loss of the session, whoever reports
    // it (the transports report only the loss).
    if (!lost.error.isSessionLost) return;
    switch (state.phase) {
      case AuthPhase.signedIn:
        // Only the client's own session ends it: a call without a token, or
        // with the token of a session the client has left, says nothing about
        // it.
        final token = lost.token;
        if (token == null || token != _sessionToken) return;
        _sessionEnded(_lostMessage(lost));
      case AuthPhase.open when state.status == null && !_rechecked:
        // The server now requires login (restarted with a newer version).
        _rechecked = true;
        unawaited(check());
      case _:
        break;
    }
  }

  /// 1007 `{kind: sessionEnded, reason, by}` says who ended the session.
  static String _lostMessage(AuthLost lost) {
    final data = lost.error.data;
    final kind = AuthErrorKind.parse(lost.kind);
    if (kind == AuthErrorKind.sessionEnded &&
        data is Map &&
        data['reason'] != null) {
      return SessionNotice.fromJson({
        'kind': 'ended',
        'reason': data['reason'],
        'by': data['by'],
      }).message;
    }
    if (kind == AuthErrorKind.userDisabled) {
      return 'Вашого користувача вимкнено';
    }
    return lost.error.message;
  }

  void _sessionEnded(String message) {
    if (state.phase != AuthPhase.signedIn) return;
    _sessionToken = null;
    final base = state.session?.base.id ?? state.baseId;
    unawaited(_forgetToken(base));
    final status = state.status;
    final entry = status == null ? null : _entryOf(status);
    if (status != null && entry != null) {
      // Asks the way into the program of an edition's module again, with the
      // server as it is now (an entry may open another session immediately).
      unawaited(() async {
        final AuthStatus now;
        try {
          now = await _api.status();
        } on RpcException {
          state = AuthState(
            phase: AuthPhase.signedOut,
            status: status,
            message: message,
          );
          return;
        }
        final start = entry.start(
          AuthEntryCall(status: now, holding: false, ended: message, ref: ref),
        );
        switch (start) {
          case AuthEntryOpen(:final open):
            await _openBy(open, now, why: message);
          case AuthEntryKeep() || AuthEntryScreen():
            state = AuthState(
              phase: AuthPhase.signedOut,
              status: now,
              message: message,
            );
        }
      }());
      state = AuthState(phase: AuthPhase.checking, status: status);
      return;
    }
    state = AuthState(
      phase: AuthPhase.signedOut,
      status: state.status,
      baseId: base,
      message: message,
    );
  }
}

final authProvider = NotifierProvider<AuthController, AuthState>(
  AuthController.new,
);

/// The signed-in user (`null` without users or before the login).
final currentUserProvider = Provider<SessionUser?>(
  (ref) => ref.watch(authProvider).user,
);
