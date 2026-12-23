/// For the downloadable archives of chekchek Community: the first-start consent
/// (`server.consent.*`) and the server's check for new versions
/// (`server.updateCheck.*`). Another build (the testers', the stand, SaaS) asks
/// for no consent and checks nothing: the server says so (`required: false`,
/// `UNAVAILABLE`), an older server has no such methods (−32601), and in both
/// cases the client shows none of it.
library;

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';

export '../../core/models/server_enums.g.dart' show UpdateStatus;

/// The number of the consent text this client shows (`consent_page.dart`). A
/// new text gets a higher number, and the user is asked again.
const consentVersion = 1;

/// `server.consent.get`.
class ConsentState {
  const ConsentState({required this.required, this.acceptedVersion});

  /// Nothing to ask: another build, a colleague connecting over the network, or
  /// an older server.
  static const none = ConsentState(required: false);

  factory ConsentState.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ConsentState(
      required: r.boolOr('required', false),
      acceptedVersion: r.optInt('acceptedVersion'),
    );
  }

  /// Whether the build asks the user at this computer for consent.
  final bool required;

  /// The number of the accepted text; `null` if none yet.
  final int? acceptedVersion;

  /// Whether this client's text is still awaiting acceptance.
  bool get pending => required && (acceptedVersion ?? 0) < consentVersion;
}

/// The latest release the server knows of.
class ProgramRelease {
  const ProgramRelease({
    required this.version,
    required this.url,
    this.publishedAt,
  });

  factory ProgramRelease.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ProgramRelease(
      version: r.requireString('version'),
      url: r.requireString('url'),
      publishedAt: DateTime.tryParse(r.stringOr('publishedAt', '')),
    );
  }

  /// `0.23.0`.
  final String version;

  /// The release page, with what is new and the archives to download.
  final String url;
  final DateTime? publishedAt;
}

/// `server.updateCheck.get`: what the check for new versions found.
class UpdateCheck {
  const UpdateCheck({
    required this.status,
    this.currentVersion = '',
    this.latest,
    this.checkedAt,
    this.postponed = false,
    this.mayChange = false,
  });

  /// The build checks nothing, or the server predates the check.
  static const unavailable = UpdateCheck(status: UpdateStatus.unavailable);

  factory UpdateCheck.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final latest = r.optMap('latest');
    return UpdateCheck(
      // A status from a newer server is treated as if the build checked
      // nothing.
      status:
          UpdateStatus.parse(r.optString('status')) ?? UpdateStatus.unavailable,
      currentVersion: r.stringOr('currentVersion', ''),
      latest: latest == null ? null : ProgramRelease.fromJson(latest),
      checkedAt: DateTime.tryParse(r.stringOr('checkedAt', '')),
      postponed: r.boolOr('postponed', false),
      mayChange: r.boolOr('mayChange', false),
    );
  }

  final UpdateStatus status;
  final String currentVersion;
  final ProgramRelease? latest;
  final DateTime? checkedAt;

  /// Whether «Пізніше» was chosen on the notice of [latest] since the program
  /// started.
  final bool postponed;

  /// Whether the user is at the computer that runs the program, and so may
  /// switch the check and postpone the notice.
  final bool mayChange;

  /// The build checks for new versions (a build for download).
  bool get configured => status != UpdateStatus.unavailable;

  /// A newer version is out: [latest].
  ProgramRelease? get newer => status == UpdateStatus.newer ? latest : null;

  /// Whether to show the new-version notice at start: there is a newer version,
  /// the user is at the program's computer, and the notice is not postponed.
  bool get notifies => newer != null && mayChange && !postponed;
}

/// The calls of `server.consent.*` and `server.updateCheck.*`.
class ProgramUpdatesApi {
  const ProgramUpdatesApi(this.rpc);

  final Rpc rpc;

  static bool _missing(RpcException e) => e.code == RpcErrorCode.methodNotFound;

  /// `server.consent.get`. An older server or `ledgerd serve --db` has nothing
  /// to ask.
  Future<ConsentState> consent() async {
    try {
      return ConsentState.fromJson(
        asJsonMap(await rpc.call('server.consent.get'), 'server.consent.get'),
      );
    } on RpcException catch (e) {
      if (_missing(e)) return ConsentState.none;
      rethrow;
    }
  }

  /// `server.consent.set {version}`: the text of [version] is accepted.
  Future<void> acceptConsent(int version) =>
      rpc.call('server.consent.set', {'version': version});

  /// `server.updateCheck.get`; a server without this method gives
  /// [UpdateCheck.unavailable].
  Future<UpdateCheck> updateCheck() async {
    try {
      return UpdateCheck.fromJson(
        asJsonMap(
          await rpc.call('server.updateCheck.get'),
          'server.updateCheck.get',
        ),
      );
    } on RpcException catch (e) {
      if (_missing(e)) return UpdateCheck.unavailable;
      rethrow;
    }
  }

  /// `server.updateCheck.set {enabled}`.
  Future<void> setEnabled(bool enabled) =>
      rpc.call('server.updateCheck.set', {'enabled': enabled});

  /// Postpones the notice of [version], the «Пізніше» action
  /// (`server.updateCheck.set {postpone}`).
  Future<void> postpone(String version) =>
      rpc.call('server.updateCheck.set', {'postpone': version});
}

final programUpdatesApiProvider = Provider<ProgramUpdatesApi>(
  (ref) => ProgramUpdatesApi(ref.watch(rpcProvider)),
);

/// `server.consent.get` of the server the client talks to.
final consentStateProvider = FutureProvider<ConsentState>(
  (ref) => ref.watch(programUpdatesApiProvider).consent(),
);

/// How long the client waits between the questions while the first check of
/// the start is on its way ([UpdateStatus.waiting]).
const updateCheckPoll = Duration(seconds: 3);

/// `server.updateCheck.get`. While the server is still waiting for the first
/// answer of its source, the client asks again every [updateCheckPoll] (the
/// startup check takes seconds). A failed call is not reported: it counts as if
/// the build checked nothing.
final updateCheckProvider = FutureProvider<UpdateCheck>((ref) async {
  final UpdateCheck check;
  try {
    check = await ref.watch(programUpdatesApiProvider).updateCheck();
  } on RpcException {
    return UpdateCheck.unavailable;
  }
  if (check.status == UpdateStatus.waiting) {
    final again = Timer(updateCheckPoll, ref.invalidateSelf);
    ref.onDispose(again.cancel);
  }
  return check;
});
