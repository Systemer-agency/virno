// Connection to a running `ledgerd` for the API integration suite.
//
// The suite talks to the server only through the app's own client classes
// (HttpRpcClient, LedgerApi and the feature APIs), so any mismatch between
// the client models and the server's JSON shows up here.
//
// Run with `tool/api_integration.sh` (builds, seeds and starts a server on a
// free port) or point it at a running server:
//   LEDGER_URL=http://127.0.0.1:8080 flutter test integration_api
// Without a reachable server every test is skipped.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

export 'meta_reads.dart';

/// The session token of the suite, read by every call of [LiveServer.rpc].
class _Session {
  String? token;
}

/// A live server and the app's clients bound to it.
///
/// The suite logs in as a user with a password, like every tool of the release.
/// The demo database of `ledgerd seed-demo` has its demo users and no
/// administrator, so its first user [userName], the «Адміністратор» of the
/// database, is created with the password of the server administrator
/// (`LEDGER_SERVER_PASSWORD`, the `OBLIK_SERVER_ADMIN_PASSWORD` of the server
/// that `tool/api_integration.sh` starts); on a database that already has users
/// it logs in with [password].
class LiveServer {
  LiveServer._(this.base, this._http, this._session)
    : rpc = HttpRpcClient(
        endpoint: ServerConfig.rpcUri(base),
        client: _http,
        timeout: const Duration(minutes: 2),
        tokenOf: () => _session.token,
      ),
      anonymous = HttpRpcClient(
        endpoint: ServerConfig.rpcUri(base),
        client: _http,
        timeout: const Duration(minutes: 2),
      ) {
    api = LedgerApi(rpc);
  }

  /// The first user of the database, which the suite works as.
  static const userName = 'API-тести';

  /// The password of [userName] and of every user that the suite creates.
  static const password = 'пароль-api-тестів';

  /// Base URL of the server.
  final Uri base;
  final http.Client _http;
  final _Session _session;

  /// A client with the session of [userName].
  final HttpRpcClient rpc;

  /// A client without a login (the screen of the login).
  final HttpRpcClient anonymous;
  late final LedgerApi api;

  /// Logs the suite in (see the class).
  Future<void> _signIn() async {
    final users = JsonReader(
      asJsonMap(await anonymous.call('auth.user.list', {'baseId': 'local'})),
    );
    final Object? session;
    if (users.boolOr('needsFirstUser', false)) {
      final serverPassword =
          Platform.environment['LEDGER_SERVER_PASSWORD'] ?? '';
      session = await anonymous.call('auth.firstUser.create', {
        'baseId': 'local',
        'name': userName,
        'password': password,
        'serverPassword': serverPassword,
      });
    } else {
      final me = users
          .mapList('users')
          .firstWhere((u) => u['name'] == userName);
      session = await anonymous.call('auth.login', {
        'baseId': 'local',
        'userId': me['id'],
        'password': password,
      });
    }
    _session.token = JsonReader(asJsonMap(session)).requireString('token');
  }

  /// Reason shown for skipped tests when no server is reachable.
  static String skipReason = 'ledgerd недоступний';

  /// Server URL from `LEDGER_URL` (or the older `LEDGER_TEST_URL`).
  static String? get configuredUrl {
    final env = Platform.environment;
    final url = env['LEDGER_URL'] ?? env['LEDGER_TEST_URL'];
    return (url == null || url.trim().isEmpty) ? null : url.trim();
  }

  /// Connects to the configured server. Returns `null` (and sets
  /// [skipReason]) when no URL is configured or `/health` does not answer.
  static Future<LiveServer?> connect() async {
    final raw = configuredUrl;
    if (raw == null) {
      skipReason = 'LEDGER_URL не задано — запустіть tool/api_integration.sh';
      return null;
    }
    final base = ServerConfig.tryParse(raw);
    if (base == null) {
      skipReason = 'LEDGER_URL має некоректний формат: $raw';
      return null;
    }
    final client = http.Client();
    try {
      final res = await client
          .get(ServerConfig.healthUri(base))
          .timeout(const Duration(seconds: 3));
      final body = jsonDecode(utf8.decode(res.bodyBytes));
      if (res.statusCode != 200 || body is! Map || body['status'] != 'ok') {
        client.close();
        skipReason = 'ledgerd за адресою $raw не відповідає на /health';
        return null;
      }
    } on Object catch (e) {
      client.close();
      skipReason = 'ledgerd за адресою $raw недоступний: $e';
      return null;
    }
    final server = LiveServer._(base, client, _Session());
    try {
      await server._signIn();
    } on Object catch (e) {
      client.close();
      skipReason = 'ledgerd за адресою $raw: вхід не вдався ($e)';
      return null;
    }
    return server;
  }

  void close() => _http.close();

  // --- shared fixtures -----------------------------------------------------

  CatalogItem? _org;

  /// The demo organization (the first one in the catalog).
  Future<CatalogItem> organization() async {
    if (_org case final o?) return o;
    final page = await api.catalogList(type: 'organization');
    if (page.items.isEmpty) {
      throw StateError('У базі немає організацій: потрібна демо-база');
    }
    return _org = page.items.first;
  }

  Future<String> orgId() async => (await organization()).id!;

  /// Last locked day of the organization, or `null`.
  Future<String?> lockDate() async {
    final r = JsonReader(
      asJsonMap(await rpc.call('period.lock.get', {'org': await orgId()})),
    );
    return r.optString('lockDate');
  }

  /// The first month in which documents can be written: the month after the
  /// period lock (the demo year is closed and locked), or the server's business
  /// month if nothing is locked.
  Future<Period> openMonth() async {
    final lock = await lockDate();
    if (lock != null) return Period.parse(lock.substring(0, 7)).next();
    final today = (await api.systemInfo()).today ?? '2026-01-01';
    return Period.parse(today.substring(0, 7));
  }

  /// The year the demo data was generated for: `demo.seed` closes and
  /// locks the whole year.
  Future<int> demoYear() async {
    final lock = await lockDate();
    if (lock == null) {
      throw StateError('Демо-рік не закрито: потрібна демо-база');
    }
    return int.parse(lock.substring(0, 4));
  }

  /// Raw JSON-RPC call for checks of fields the models do not keep.
  Future<JsonMap> callMap(String method, [JsonMap? params]) async =>
      asJsonMap(await rpc.call(method, params), method);

  Future<List<JsonMap>> callList(String method, [JsonMap? params]) async => [
    for (final e in asJsonList(await rpc.call(method, params), method))
      asJsonMap(e, method),
  ];

  /// First catalog item of [type] matching [where].
  Future<CatalogItem> findItem(
    String type,
    bool Function(CatalogItem) where, {
    String? org,
  }) async {
    final page = await api.catalogList(type: type, org: org, limit: 500);
    final found = page.items.where((i) => !i.isGroup && where(i)).firstOrNull;
    if (found == null) {
      throw StateError('Немає елемента довідника «$type» за умовою');
    }
    return found;
  }

  /// Unique suffix for names created by a test run.
  static String uniqueSuffix() =>
      DateTime.now().microsecondsSinceEpoch.toRadixString(36).toUpperCase();
}
