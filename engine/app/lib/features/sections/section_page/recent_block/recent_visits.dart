import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/json.dart';
import '../../../../core/providers.dart';
import '../../../../core/rpc/rpc_client.dart';
import '../../../../core/ui_prefs.dart';
import '../../../auth/auth_controller.dart';
import '../../../bases/bases_api.dart';

/// One document the user opened: its id, its type code and when. Nothing else
/// is stored (no number, counterparty or amount), because the «Нещодавні» rows
/// are read from the server with the current rights (`doc.list {ids}`).
@immutable
class RecentVisit {
  const RecentVisit({required this.id, required this.type, required this.at});

  final String id;
  final String type;

  /// When it was opened, UTC.
  final DateTime at;

  JsonMap toJson() => {
    'id': id,
    'type': type,
    // Whole seconds, as RFC 3339 writes them: the moment is for the order.
    'at': '${at.toUtc().toIso8601String().split('.').first}Z',
  };

  /// `null` for anything that is not an entry the server would take: a
  /// damaged value must never break the page.
  static RecentVisit? tryParse(Object? json) {
    if (json is! Map) return null;
    final id = json['id'];
    final type = json['type'];
    final at = DateTime.tryParse('${json['at']}');
    if (id is! String || id.isEmpty || type is! String || type.isEmpty) {
      return null;
    }
    if (at == null) return null;
    return RecentVisit(id: id, type: type, at: at.toUtc());
  }

  static List<RecentVisit> listOf(Object? json) => [
    if (json is List)
      for (final e in json) ?tryParse(e),
  ];

  @override
  bool operator ==(Object other) =>
      other is RecentVisit &&
      other.id == id &&
      other.type == type &&
      other.at == at;

  @override
  int get hashCode => Object.hash(id, type, at);

  @override
  String toString() => 'RecentVisit($id, $type, $at)';
}

/// The documents the user opened recently, newest first: «Мої» in the
/// «Нещодавні» block.
///
/// A document form reports that it was opened with one call,
/// [RecentVisits.opened]. The list grows in the client's memory immediately
/// (the section page under the form shows it on the way back) and is written
/// into the user's preferences in the database (`ui.prefs` key
/// [UiPrefKeys.recentDocuments]) at most once in [writeEvery], when the app is
/// hidden and, as the page's last act, when it goes away (`keepalive`). Before
/// a write, the database's list is read again and merged with this one, so the
/// user's two devices do not wipe out each other's documents.
///
/// The list belongs to the user and the database: another user or another
/// database starts from its own stored list (until the preferences are read
/// again, the ones at hand are those read for the previous one), and what the
/// previous one opened and has not yet written goes to its own database, never
/// to the new one, before «Вийти» or «Відкрити» of another database ends the
/// session ([sessionLeaveProvider]).
final recentVisitsProvider = NotifierProvider<RecentVisits, List<RecentVisit>>(
  RecentVisits.new,
);

class RecentVisits extends Notifier<List<RecentVisit>> {
  /// The most entries kept (the server's `MAX_RECENT_DOCUMENTS`).
  static const maxEntries = 50;

  /// How often at most the list is written while documents are opened.
  static const writeEvery = Duration(seconds: 30);

  /// The clock for the opening times; a test sets its own.
  @visibleForTesting
  static DateTime Function() now = DateTime.now;

  /// The user and database the list belongs to.
  (String?, String?)? _owner;

  /// The database's list as last read or written.
  List<RecentVisit> _stored = const [];

  /// The preferences at hand when the user or database changed: they were read
  /// for the previous one and are not this one's list.
  JsonMap? _foreign;

  /// Opened in this session and not yet written (a write on its way
  /// included: they leave when the server took them).
  List<RecentVisit> _opened = const [];
  bool _dirty = false;

  /// The write on its way.
  Future<void>? _writing;

  /// Set when the server has no `recentDocuments` or rejects the value: the
  /// list stays in memory and the server is not asked again.
  bool _refused = false;
  Timer? _timer;

  @override
  List<RecentVisit> build() {
    final owner = (
      ref.watch(clientBaseIdProvider),
      ref.watch(authProvider.select((a) => a.user?.id)),
    );
    if (owner != _owner) {
      // Another user or database: what was opened before is not theirs.
      final switched = _owner != null;
      _owner = owner;
      _stored = const [];
      _opened = const [];
      _dirty = false;
      _refused = false;
      if (switched) {
        // Until they are read again (reloadClientState), the preferences at
        // hand belong to the previous one; this list is read immediately.
        _foreign = ref.read(serverPrefsProvider).value;
        unawaited(_load(owner));
      }
    }
    final prefs = ref.watch(serverPrefsProvider).value;
    if (prefs != null && !identical(prefs, _foreign)) {
      _foreign = null;
      _stored = RecentVisit.listOf(prefs[UiPrefKeys.recentDocuments]);
    }
    final lifecycle = AppLifecycleListener(onHide: () => unawaited(flush()));
    final stopWatching = ref
        .watch(pageExitProvider)
        .watch(onExit: _onPageExit, onReturn: () {});
    final stopLeave = ref.read(sessionLeaveProvider).add(_owed);
    ref.onDispose(() {
      lifecycle.dispose();
      stopWatching();
      stopLeave();
      _timer?.cancel();
      _timer = null;
    });
    // A rebuild (the preferences came again) keeps the write it owed.
    if (_dirty) _schedule();
    return join(_opened, _stored);
  }

  /// Records that document [id] of type [type] was opened in a form; it goes
  /// first in the list.
  void opened(String id, String type) {
    if (id.isEmpty || type.isEmpty) return;
    final visit = RecentVisit(id: id, type: type, at: now().toUtc());
    _opened = join([visit], _opened);
    _dirty = true;
    state = join(_opened, _stored);
    _schedule();
  }

  /// The entries of [newer] and [older] by id, each with its latest
  /// opening, the newest first, at most [maxEntries].
  static List<RecentVisit> join(
    List<RecentVisit> newer,
    List<RecentVisit> older,
  ) {
    final byId = <String, RecentVisit>{};
    for (final v in [...newer, ...older]) {
      final had = byId[v.id];
      if (had == null || v.at.isAfter(had.at)) byId[v.id] = v;
    }
    final all = byId.values.toList()..sort((a, b) => b.at.compareTo(a.at));
    return all.length > maxEntries ? all.sublist(0, maxEntries) : all;
  }

  void _schedule() {
    if (_refused) return;
    _timer ??= Timer(writeEvery, () {
      _timer = null;
      unawaited(flush());
    });
  }

  /// The database's list, as the server currently stores it.
  Future<List<RecentVisit>> _read() async {
    final got = asJsonMap(
      await ref.read(rpcProvider).call('ui.prefs.get', {
        'keys': [UiPrefKeys.recentDocuments],
      }),
    );
    final values = got['values'] is Map ? asJsonMap(got['values']) : got;
    return RecentVisit.listOf(values[UiPrefKeys.recentDocuments]);
  }

  /// Reads the list of [owner] after the user or database changed.
  Future<void> _load((String?, String?) owner) async {
    try {
      final base = await _read();
      if (!ref.mounted || owner != _owner || _foreign == null) return;
      _foreign = null;
      _stored = base;
      state = join(_opened, _stored);
    } on Object {
      // The database preferences arrive through serverPrefsProvider anyway.
    }
  }

  /// What is still owed to the ending session ([sessionLeaveProvider]): the
  /// write in flight and what was opened after it; `null` if nothing.
  Future<void>? _owed() {
    if (_refused || (!_dirty && _writing == null)) return null;
    return () async {
      await _writing;
      await flush();
    }();
  }

  /// Writes what was opened since the last write, after reading the database's
  /// list again and merging with it. A failure in transit keeps it for next
  /// time; a server without the preferences, or one that rejects the value, is
  /// not asked again in this session. If a write is already in flight, that one
  /// is returned, and whatever is opened meanwhile goes with the next.
  Future<void> flush() {
    final writing = _writing;
    if (writing != null) return writing;
    if (!_dirty || _refused) return Future.value();
    return _writing = _write().whenComplete(() {
      _writing = null;
      // Opened while the write was on its way.
      if (_dirty && ref.mounted) _schedule();
    });
  }

  Future<void> _write() async {
    _timer?.cancel();
    _timer = null;
    _dirty = false;
    final owner = _owner;
    final opened = _opened;
    try {
      final rpc = ref.read(rpcProvider);
      final base = await _read();
      if (!ref.mounted || owner != _owner) return;
      final list = join(opened, join(base, _stored));
      await rpc.call('ui.prefs.set', {
        'values': {
          UiPrefKeys.recentDocuments: [for (final v in list) v.toJson()],
        },
      });
      if (!ref.mounted || owner != _owner) return;
      _stored = list;
      _opened = [
        for (final v in _opened)
          if (!opened.contains(v)) v,
      ];
      state = join(_opened, _stored);
    } on RpcException catch (e) {
      if (!ref.mounted || owner != _owner) return;
      if (e.code == RpcErrorCode.methodNotFound ||
          e.code == RpcErrorCode.validation) {
        // An older server, or a value it does not take: kept in memory.
        _refused = true;
        return;
      }
      _dirty = true;
      _schedule();
    } on Object {
      // With a damaged response, the list stays in memory, as with an older
      // server.
      _refused = true;
    }
  }

  /// When the page goes away, the list is sent with a request that outlives it
  /// (`page_exit.dart`), without reading the database again. This happens even
  /// if a write is in flight: the hidden page started it a moment ago, and the
  /// closing page would take it down unfinished.
  void _onPageExit() {
    if (_opened.isEmpty || _refused) return;
    final rpc = ref.read(rpcProvider);
    if (rpc is! ExitTransport) return;
    _dirty = false;
    final list = join(_opened, _stored);
    (rpc as ExitTransport).callOnExit('ui.prefs.set', {
      'values': {
        UiPrefKeys.recentDocuments: [for (final v in list) v.toJson()],
      },
    });
  }
}

/// The ids of the visited documents of [types], newest first: at most `limit`
/// (`doc.list {ids}` takes 100).
List<String> recentIdsOf(
  List<RecentVisit> visits,
  Iterable<String> types, {
  int limit = 100,
}) {
  final wanted = types.toSet();
  return [
    for (final v in visits)
      if (wanted.contains(v.type)) v.id,
  ].take(limit).toList();
}
