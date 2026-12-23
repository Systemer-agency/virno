import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/models/server_enums.g.dart';

// TokenSource, the source of a token, is generated.
export '../../core/models/server_enums.g.dart' show TokenSource;

/// [TokenSource.parse] with the fallback of the client: an unknown or missing
/// source is [TokenSource.none] (the reports wait on this computer).
TokenSource tokenSourceOf(String? wire) =>
    TokenSource.parse(wire) ?? TokenSource.none;

/// One of the two tokens, without its value.
class BugTokenInfo {
  const BugTokenInfo({
    this.source = TokenSource.none,
    this.configured = false,
    this.last4,
    this.login,
    this.checkedAt,
    this.checkError,
    this.builtIn = false,
  });

  factory BugTokenInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BugTokenInfo(
      source: tokenSourceOf(r.optString('source')),
      configured: r.boolOr('configured', false),
      last4: r.optString('last4'),
      login: r.optString('login'),
      checkedAt: r.optString('checkedAt'),
      checkError: r.optString('checkError'),
      builtIn: r.boolOr('builtIn', false),
    );
  }

  final TokenSource source;
  final bool configured;
  final String? last4;
  final String? login;
  final String? checkedAt;
  final String? checkError;
  final bool builtIn;
}

/// `bug.token.get`: the state of the bug report tokens.
class BugTokenState {
  const BugTokenState({
    this.issues = const BugTokenInfo(),
    this.files = const BugTokenInfo(),
    this.repo = '',
    this.filesRepo = '',
    this.webUrl = 'https://github.com',
    this.author,
    this.canChange = false,
  });

  factory BugTokenState.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BugTokenState(
      issues: BugTokenInfo.fromJson(r.mapOr('issues')),
      files: BugTokenInfo.fromJson(r.mapOr('files')),
      repo: r.stringOr('repo', ''),
      filesRepo: r.stringOr('filesRepo', ''),
      webUrl: r.stringOr('webUrl', 'https://github.com'),
      author: r.optString('author'),
      canChange: r.boolOr('canChange', false),
    );
  }

  final BugTokenInfo issues;
  final BugTokenInfo files;

  /// `owner/repo` of the issues and of the files: the configuration of the
  /// build, never written into the texts.
  final String repo;
  final String filesRepo;

  /// `https://github.com`.
  final String webUrl;

  /// The login under which the next issue is created (from the user's checked
  /// token).
  final String? author;

  /// This computer runs the program: the tokens may be changed here.
  final bool canChange;

  /// «Від імені: …» of the report dialog and the status of the settings.
  String get authorLine => switch ((issues.source, author)) {
    (TokenSource.user, final String login) => '@$login (ваш токен)',
    (TokenSource.user, null) => 'ваш токен (ще не перевірено)',
    (TokenSource.builtIn, _) => 'вбудований токен програми',
    (TokenSource.none, _) =>
      'немає токена — повідомлення збережеться на цьому комп\'ютері',
  };
}

/// The check of one token (`bug.token.check`, `bug.token.set`).
class BugTokenCheck {
  const BugTokenCheck({
    required this.ok,
    this.login,
    this.code,
    this.message,
    this.step,
  });

  factory BugTokenCheck.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BugTokenCheck(
      ok: r.boolOr('ok', false),
      login: r.optString('login'),
      code: r.optString('code'),
      message: r.optString('message'),
      step: r.optInt('step'),
    );
  }

  final bool ok;
  final String? login;
  final String? code;

  /// What to fix (Ukrainian), with the step of the hint.
  final String? message;

  /// The step of «Як створити токен» that fixes the problem.
  final int? step;
}

/// The answer of `bug.token.set` / `bug.token.check`.
class BugTokenCheckResult {
  const BugTokenCheckResult({required this.state, this.issues, this.files});

  factory BugTokenCheckResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final issues = r.optMap('issues');
    final files = r.optMap('files');
    return BugTokenCheckResult(
      state: BugTokenState.fromJson(r.mapOr('state')),
      issues: issues == null ? null : BugTokenCheck.fromJson(issues),
      files: files == null ? null : BugTokenCheck.fromJson(files),
    );
  }

  final BugTokenState state;
  final BugTokenCheck? issues;
  final BugTokenCheck? files;
}

/// `bug.token.*`.
class BugTokenApi {
  const BugTokenApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, [JsonMap? params]) async =>
      asJsonMap(await rpc.call(method, params), method);

  JsonMap _tokens(String? issues, String? files) => {
    if (issues != null && issues.trim().isNotEmpty) 'issuesToken': issues,
    if (files != null && files.trim().isNotEmpty) 'filesToken': files,
  };

  Future<BugTokenState> get() async =>
      BugTokenState.fromJson(await _map('bug.token.get'));

  /// Saves the given tokens (an empty one is left unchanged) and checks them.
  /// This is a server action that needs the server administrator password.
  Future<BugTokenCheckResult> set({
    String? issues,
    String? files,
    String? serverPassword,
  }) async => BugTokenCheckResult.fromJson(
    await _map('bug.token.set', {
      ..._tokens(issues, files),
      'serverPassword': ?serverPassword,
    }),
  );

  /// Checks the given tokens without saving them; if none are given, checks the
  /// saved ones.
  Future<BugTokenCheckResult> check({String? issues, String? files}) async =>
      BugTokenCheckResult.fromJson(
        await _map('bug.token.check', _tokens(issues, files)),
      );

  Future<BugTokenState> reset({String? serverPassword}) async =>
      BugTokenState.fromJson(
        await _map('bug.token.reset', {'serverPassword': ?serverPassword}),
      );
}

final bugTokenApiProvider = Provider<BugTokenApi>(
  (ref) => BugTokenApi(ref.watch(rpcProvider)),
);

/// `bug.token.get` for the settings and the report dialog.
final bugTokenStateProvider = FutureProvider.autoDispose<BugTokenState>(
  (ref) => ref.watch(bugTokenApiProvider).get(),
);
