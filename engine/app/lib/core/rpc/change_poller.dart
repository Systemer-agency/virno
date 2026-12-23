/// Polls `changes.since`, over the same `POST /rpc` as every other call, for
/// other users' changes, who else has an object open and the state of the
/// connection to the server. There is no socket: the server keeps no connection
/// per window, and a mobile or desktop OS may suspend a background client at
/// any time.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:ui' show AppLifecycleState;

import '../json.dart';
import '../models/notification.dart';
import 'rpc_client.dart';
import 'session_token.dart';

enum LiveStatus {
  connecting,
  connected,
  disconnected;

  String get label => switch (this) {
    LiveStatus.connecting => 'Підключення до сервера…',
    LiveStatus.connected => 'Сервер на зв\'язку',
    LiveStatus.disconnected =>
      'Немає зв\'язку з сервером (програма пробує знову)',
  };
}

/// How often the poller asks, depending on whether the window is in front
/// ([active]), shown behind other windows ([background]), in a browser tab that
/// is not shown ([hidden]), or put away by the OS ([stopped]).
enum PollPace { active, background, hidden, stopped }

/// The pace for the app's lifecycle [state] (`null` means not reported yet, so
/// in front). The web reports `inactive` when the tab loses focus and `hidden`
/// when it is not shown. A hidden tab still polls, more slowly, but reports no
/// presence to the server (nobody is looking at it). A native client (desktop,
/// later Android/iOS) stops when it is hidden: a mobile OS suspends it there
/// anyway, and nobody is looking at the window.
PollPace pollPaceOf(AppLifecycleState? state, {required bool web}) =>
    switch (state) {
      null || AppLifecycleState.resumed => PollPace.active,
      AppLifecycleState.inactive => PollPace.background,
      AppLifecycleState.hidden ||
      AppLifecycleState.paused => web ? PollPace.hidden : PollPace.stopped,
      AppLifecycleState.detached => PollPace.stopped,
    };

/// Why the server may now be a different one.
enum ServerChangeReason {
  /// A different `build` answers: `ledgerd` was replaced by a new version.
  build,

  /// The first answer after the server could not be reached: it may have
  /// been restarted, reset or updated in between.
  reconnected,
}

/// The «сервер міг змінитися» signal: the client reads the organizations,
/// sections and settings again, checks for a newer client and reloads the
/// requests that failed. The metadata is read again only if the `metaHash` in
/// the answer differs from the one it was read under, so a reconnect to the
/// same build with the same rights reads nothing.
///
/// There is no `==`: two signals in a row are two events for a listener.
class ServerChange {
  ServerChange(this.reason, this.build);

  final ServerChangeReason reason;

  /// The build answering now (`version build`, as in `GET /health`).
  final String build;

  @override
  String toString() => 'ServerChange(${reason.name}, $build)';
}

/// The client's position in one database's change feed.
class _Feed {
  String? generation;
  int? cursor;
}

/// Polls `changes.since` and turns its answers into [ChangeNotification]s, so
/// [changes] feeds every list (`reloadOnChanges`, `others_changes.dart`).
///
/// - The first call for a database goes without a cursor and only learns it;
///   the cursor and the generation are kept in memory, per database.
/// - `reset: true` (another generation, a cursor older than the cleanup, too
///   many changes) becomes one change of `"*"`: the client drops its caches as
///   after a database reset.
/// - It polls every 3 s in front, every 30 s in the background and not at all
///   when the OS put the app away ([pace]); back in front, it asks at once.
/// - After an error it waits longer each time, up to 30 s.
/// - A 1007 that ends the session (the session ended, not signed in) is
///   reported by the transport and the client shows the login; the poller waits
///   for a new session. A 1007 that only rejects the call (`FORBIDDEN`) does
///   not end the session: the poller goes on, with the pause used after errors,
///   until the right is given back.
/// - It sends `presence.set` when the open object changes, every 10 s while the
///   window is shown and when it comes back to the front. A hidden tab sends
///   none, and the server forgets it after 30 s (presence lives in the server's
///   memory). The objects open in this window are sent as `watch`, and the
///   answer says who else has them open ([presence]). When the page goes away
///   ([pageExit]: a closed tab or browser), the window reports that it has
///   nothing open, so others' «Також відкрито» does not name a closed browser;
///   the server forgets a window that went away without a word 30 s after its
///   last `presence.set`.
class ChangePoller {
  ChangePoller({required this._rpc, this._tokenOf});

  /// The interval in front (fixed, no setting).
  static const activeInterval = Duration(seconds: 3);

  /// The interval in the background.
  static const backgroundInterval = Duration(seconds: 30);

  /// The longest pause after errors.
  static const maxRetryDelay = Duration(seconds: 30);

  /// How often the open object is reported again: the server keeps it 30 s
  /// (`presence::TTL_SECS`), so a heartbeat skipped while the database is busy
  /// with a write does not make the window vanish.
  static const presenceInterval = Duration(seconds: 10);

  /// At most this many open objects go as `watch` (the newest).
  static const maxWatched = 20;

  final Rpc _rpc;
  final String? Function()? _tokenOf;

  final _changes = StreamController<ChangeNotification>.broadcast();
  final _status = StreamController<LiveStatus>.broadcast();
  final _presence = StreamController<PresenceNotice>.broadcast();
  final _serverChanges = StreamController<ServerChange>.broadcast();
  final _builds = StreamController<String>.broadcast();
  final _metaHashes = StreamController<String>.broadcast();

  final _feeds = <String, _Feed>{};
  LiveStatus _current = LiveStatus.connecting;
  PollPace _pace = PollPace.active;
  String? _build;
  String? _metaHash;

  /// A poll has answered or failed at least once.
  bool _polled = false;

  /// Who waits for the first poll ([metaHashKnown]).
  final _firstPoll = <Completer<String?>>[];
  Timer? _timer;
  Timer? _heartbeat;
  bool _started = false;
  bool _disposed = false;
  bool _inFlight = false;
  bool _again = false;

  /// The number of errors in a row (0 after an answer).
  int _failures = 0;

  /// The server could not be reached since the last answer.
  bool _unreachable = false;

  /// 1007 that ends the session: no polling until another session
  /// ([sessionChanged]).
  bool _signedOut = false;

  /// Bumped by [sessionChanged]: an answer to a call made for another
  /// session is dropped.
  int _session = 0;

  String? _presenceObject;
  String _presenceMode = 'view';
  List<String> _watched = const [];

  /// The users last reported for each object (to report only what changed).
  final _told = <String, String>{};

  /// The changes from the feed, one item per change.
  Stream<ChangeNotification> get changes => _changes.stream;

  /// Who has a watched object open; an empty list means nobody any more.
  Stream<PresenceNotice> get presence => _presence.stream;
  Stream<LiveStatus> get statusChanges => _status.stream;

  /// «Сервер міг змінитися».
  Stream<ServerChange> get serverChanges => _serverChanges.stream;

  /// The server build: the first one known and then every new one.
  Stream<String> get builds => _builds.stream;

  /// The server's `metaHash` for this session (it reflects the build and the
  /// caller's rights): the first one known and then every new one.
  Stream<String> get metaHashes => _metaHashes.stream;

  /// The `metaHash` in the server's last answer (`null` if there is none yet,
  /// or the server does not send one).
  String? get metaHash => _metaHash;

  /// The `metaHash` once the first poll has answered. It returns at once if one
  /// already has, or if no poll is coming soon (not started, signed out, the
  /// app put away); otherwise after the first answer or failure. `null` if the
  /// server did not send one.
  Future<String?> metaHashKnown() {
    if (_polled ||
        !_started ||
        _disposed ||
        _signedOut ||
        _pace == PollPace.stopped) {
      return Future.value(_metaHash);
    }
    final waiter = Completer<String?>();
    _firstPoll.add(waiter);
    return waiter.future;
  }

  void _pollDone() {
    _polled = true;
    for (final w in _firstPoll) {
      if (!w.isCompleted) w.complete(_metaHash);
    }
    _firstPoll.clear();
  }

  LiveStatus get status => _current;
  PollPace get pace => _pace;

  /// The build of the server that answered last (`null` before any answer).
  String? get build => _build;

  /// Errors in a row (0 after an answer).
  int get failedAttempts => _failures;

  /// The object passed to the last [setPresence] (for tests and diagnostics).
  String? get presenceObject => _presenceObject;

  /// The objects that go as `watch`.
  List<String> get watched => _watched;

  /// The pause before the next call: the [pace] interval after an answer; after
  /// [failures] errors in a row, it doubles from the interval up to
  /// [maxRetryDelay] (3, 6, 12, 24, 30 s in front).
  static Duration delayFor(PollPace pace, int failures) {
    final interval = pace == PollPace.active
        ? activeInterval
        : backgroundInterval;
    if (failures <= 0) return interval;
    final ms = interval.inMilliseconds * (1 << (failures - 1).clamp(0, 20));
    return ms >= maxRetryDelay.inMilliseconds
        ? (interval > maxRetryDelay ? interval : maxRetryDelay)
        : Duration(milliseconds: ms);
  }

  void start() {
    if (_started || _disposed) return;
    _started = true;
    pollNow();
  }

  /// Asks the server now (back in front, a new object open, tests); if a call
  /// is in flight, another one follows it.
  void pollNow() {
    if (!_started || _disposed || _pace == PollPace.stopped) return;
    if (_inFlight) {
      _again = true;
      return;
    }
    _timer?.cancel();
    _timer = null;
    unawaited(_poll());
  }

  /// Called when the app lifecycle changes the [pace]; back in front, it asks
  /// at once.
  set pace(PollPace pace) {
    if (pace == _pace || _disposed) return;
    final was = _pace;
    _pace = pace;
    if (pace == PollPace.stopped) {
      _timer?.cancel();
      _timer = null;
      _heartbeat?.cancel();
      _heartbeat = null;
      return;
    }
    if (pace == PollPace.hidden) {
      // Not shown: no presence heartbeat; polling goes on, more slowly.
      _heartbeat?.cancel();
      _heartbeat = null;
    }
    final unseen = was == PollPace.stopped || was == PollPace.hidden;
    if (pace != PollPace.hidden &&
        (unseen || (pace == PollPace.active && was == PollPace.background))) {
      // Shown again: a hidden tab sent no heartbeat, so others see this window
      // again at once.
      if (_presenceObject != null) _sendPresence();
      _restartHeartbeat();
    }
    if (pace == PollPace.active || was == PollPace.stopped) {
      pollNow();
    } else if (!_inFlight && _timer != null) {
      _schedule(delayFor(pace, _failures));
    }
  }

  /// Another session started (a login, another database, a logout): the poller
  /// asks again with it and reports the open object to it.
  void sessionChanged() {
    if (_disposed) return;
    _session++;
    _signedOut = false;
    _told.clear();
    if (_presenceObject != null) _sendPresence();
    _restartHeartbeat();
    pollNow();
  }

  /// Tells the server what this window has open: `document:<id>` or
  /// `catalog:<id>`, for viewing or editing; `null` means nothing. The same
  /// presence is not sent twice.
  void setPresence(String? object, {bool editing = false}) {
    final mode = editing ? 'edit' : 'view';
    if (object == _presenceObject && mode == _presenceMode) return;
    final had = _presenceObject != null;
    _presenceObject = object;
    _presenceMode = mode;
    _restartHeartbeat();
    if (object == null && !had) return;
    _sendPresence();
  }

  /// The page is going away (`page_exit.dart`), so the window has nothing open
  /// any more. The call outlives the page ([ExitTransport]) and the heartbeat
  /// stops. What the window had open is kept for [pageReturned].
  void pageExit() {
    if (_disposed || _presenceObject == null || _token == null) return;
    _heartbeat?.cancel();
    _heartbeat = null;
    final rpc = _rpc;
    if (rpc is ExitTransport) {
      (rpc as ExitTransport).callOnExit('presence.set', const {});
    } else {
      unawaited(
        rpc
            .call('presence.set', const {})
            .then<void>((_) {}, onError: (Object _) {}),
      );
    }
  }

  /// The page came back from the cache of the browser: the window tells
  /// what it has open again.
  void pageReturned() {
    if (_disposed || _presenceObject == null) return;
    _sendPresence();
    _restartHeartbeat();
  }

  /// The objects open in this window (newest last): their presence comes with
  /// every answer. A newly opened one is asked about at once.
  void watch(Iterable<String> objects) {
    final distinct = <String>[];
    for (final o in objects.toList().reversed) {
      if (!distinct.contains(o)) distinct.add(o);
      if (distinct.length == maxWatched) break;
    }
    final next = distinct.reversed.toList();
    if (_sameList(next, _watched)) return;
    final added = next.any((o) => !_watched.contains(o));
    _watched = List.unmodifiable(next);
    if (added) pollNow();
  }

  static bool _sameList(List<String> a, List<String> b) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) return false;
    }
    return true;
  }

  String? get _token {
    final t = _tokenOf?.call();
    return t == null || t.isEmpty ? null : t;
  }

  /// The session's database (from `<baseId>.<secret>`); `''` without one (a
  /// server with one database and no login).
  String get _baseKey => SessionToken.baseOf(_token);

  void _setStatus(LiveStatus s) {
    if (_current == s || _disposed) return;
    _current = s;
    _status.add(s);
  }

  void _schedule(Duration delay) {
    _timer?.cancel();
    _timer = null;
    if (_disposed || _signedOut || _pace == PollPace.stopped) return;
    _timer = Timer(delay, () {
      _timer = null;
      unawaited(_poll());
    });
  }

  Future<void> _poll() async {
    if (_disposed || _signedOut || _pace == PollPace.stopped) return;
    _inFlight = true;
    final session = _session;
    final key = _baseKey;
    final feed = _feeds.putIfAbsent(key, _Feed.new);
    final watched = _watched;
    try {
      final Object? result;
      try {
        result = await _rpc.call('changes.since', {
          'generation': ?feed.generation,
          'cursor': ?feed.cursor,
          if (watched.isNotEmpty) 'watch': watched,
        });
      } on RpcException catch (e) {
        if (_disposed || session != _session) return;
        _onError(e);
        return;
      }
      if (_disposed || session != _session) return;
      _onAnswer(feed, watched, result is Map ? asJsonMap(result) : const {});
    } finally {
      _inFlight = false;
      _pollDone();
      if (!_disposed) {
        if (_again || session != _session) {
          _again = false;
          pollNow();
        } else if (_timer == null) {
          _schedule(delayFor(_pace, _failures));
        }
      }
    }
  }

  void _onError(RpcException e) {
    if (e.isSessionLost) {
      // The transport has reported it: the client shows the login. The
      // server answers, so the link is fine.
      _failures = 0;
      _signedOut = true;
      _setStatus(LiveStatus.connected);
      return;
    }
    _failures++;
    if (e.isTransport) {
      _unreachable = true;
      _setStatus(LiveStatus.disconnected);
    } else if (!_unreachable) {
      // The server answered with an error (1009 while it updates the database,
      // an older server without the method, 1007 `FORBIDDEN`): it is reachable,
      // so the poller only waits longer.
      _setStatus(LiveStatus.connected);
    }
  }

  void _onAnswer(_Feed feed, List<String> watched, JsonMap answer) {
    final r = JsonReader(answer);
    final recovered = _unreachable;
    _failures = 0;
    _unreachable = false;
    _setStatus(LiveStatus.connected);

    // Before «сервер міг змінитися»: its listener compares the metaHash.
    final metaHash = r.optString('metaHash');
    if (metaHash != null && metaHash.isNotEmpty && metaHash != _metaHash) {
      _metaHash = metaHash;
      _metaHashes.add(metaHash);
    }

    final build = r.optString('build');
    if (build != null && build.isNotEmpty) {
      final was = _build;
      _build = build;
      if (was != build) _builds.add(build);
      if (was != null && was != build) {
        _serverChanges.add(ServerChange(ServerChangeReason.build, build));
      } else if (recovered) {
        _serverChanges.add(ServerChange(ServerChangeReason.reconnected, build));
      }
    } else if (recovered) {
      _serverChanges.add(
        ServerChange(ServerChangeReason.reconnected, _build ?? ''),
      );
    }

    final generation = r.optString('generation');
    final known = feed.cursor != null;
    final otherGeneration =
        known &&
        generation != null &&
        feed.generation != null &&
        generation != feed.generation;
    final reset = known && (r.boolOr('reset', false) || otherGeneration);
    if (generation != null) feed.generation = generation;
    final cursor = r.optInt('cursor');
    if (cursor != null) feed.cursor = cursor;

    if (reset) {
      // `action` distinguishes a reset or restore of the database (another
      // generation) from a cursor the feed no longer has.
      _changes.add(
        ChangeNotification(
          entity: '*',
          action: otherGeneration ? 'GENERATION' : 'RESET',
        ),
      );
    } else if (known) {
      for (final c in r.mapList('changes')) {
        _changes.add(ChangeNotification.fromJson(c));
      }
    }
    _onPresence(watched, r.mapList('presence'));
  }

  void _onPresence(List<String> watched, List<JsonMap> entries) {
    final now = <String, PresenceNotice>{
      for (final o in watched) o: PresenceNotice(object: o, users: const []),
    };
    for (final e in entries) {
      final notice = PresenceNotice.fromJson(e);
      if (notice.object.isNotEmpty) now[notice.object] = notice;
    }
    for (final gone in _told.keys.where((o) => !now.containsKey(o)).toList()) {
      _told.remove(gone);
      _presence.add(PresenceNotice(object: gone, users: const []));
    }
    for (final MapEntry(key: object, value: notice) in now.entries) {
      final users = jsonEncode([
        for (final u in notice.users) [u.sessionId, u.userId, u.name, u.mode],
      ]);
      if (_told[object] == users) continue;
      final first = !_told.containsKey(object);
      _told[object] = users;
      // There is nothing to clear when nobody is on an object that was never
      // reported.
      if (first && notice.users.isEmpty) continue;
      _presence.add(notice);
    }
  }

  void _restartHeartbeat() {
    _heartbeat?.cancel();
    _heartbeat = null;
    // Only a session has a presence; a new one restarts it.
    if (_disposed ||
        _presenceObject == null ||
        _token == null ||
        _pace == PollPace.stopped ||
        _pace == PollPace.hidden) {
      return;
    }
    _heartbeat = Timer.periodic(presenceInterval, (_) => _sendPresence());
  }

  /// `presence.set {object?, mode}`; only a session has presence. A failure is
  /// not shown: presence is only a hint, and the next one comes ten seconds
  /// later.
  void _sendPresence() {
    if (_disposed || _token == null) return;
    final object = _presenceObject;
    unawaited(
      _rpc
          .call('presence.set', {'object': ?object, 'mode': _presenceMode})
          .then<void>((_) {}, onError: (Object _) {}),
    );
  }

  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    _timer?.cancel();
    _heartbeat?.cancel();
    await _changes.close();
    await _status.close();
    await _presence.close();
    await _serverChanges.close();
    await _builds.close();
    await _metaHashes.close();
    _pollDone();
  }
}
