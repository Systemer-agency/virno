import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'json.dart';
import 'providers.dart';
import 'rpc/rpc_client.dart';
import 'storage/key_value_store.dart';

/// Keys of the user preferences stored in the open database.
abstract final class UiPrefKeys {
  static const selectedOrg = 'selectedOrg';
  static const workingPeriod = 'workingPeriod';
  static const showAllSections = 'showAllSections';
  static const showTechCodes = 'showTechnicalCodes';
  static const navCollapsed = 'navCollapsed';

  /// Codes of the favourite reports in the order they were starred: per user,
  /// the same on every device.
  static const favoriteReports = 'favoriteReports';

  /// The documents the user opened recently, the newest first: at most 50
  /// entries `{id, type, at}` (the id of a document, the code of its type, the
  /// moment in RFC 3339). Nothing else: no names, no amounts. Stored per user
  /// in this database (`pri_core_user_prefs`), the same on every device
  /// («Нещодавні» of the workplace of a section,
  /// `features/sections/section_page/recent_block/recent_visits.dart`).
  static const recentDocuments = 'recentDocuments';

  /// SnackBar «Анна Коваль провів(-ла) …» about the changes of other users
  /// (`ui.notifyOthers`); `true` by default.
  static const notifyOthers = 'notifyOthers';

  /// «Після проведення лишатися в документі» (`ui.stayAfterPost`):
  /// Ctrl+Enter of a document form posts and keeps it open; `false` by
  /// default.
  static const stayAfterPost = 'stayAfterPost';

  /// The divider of a `SplitPane`, `{"f": 0.32, "c": false}`: the share of the
  /// second pane and whether it is collapsed.
  static String split(String id) => 'split.$id';

  /// Sort of a table: `{"key": "total", "asc": false}`.
  static String sort(String id) => 'sort.$id';

  /// Column widths of a table set by dragging: `{"<column>": 140}`.
  static String columns(String id) => 'cols.$id';

  /// The table columns the user chose, which are shown and in what order
  /// (`DenseTable.columnsPrefsId`):
  /// `{"order": ["date", …], "hidden": ["comment"]}`.
  static String columnView(String id) => 'view.$id';

  /// Last tab of the postings panel of a document type: `"gl"`,
  /// `"<register>"`, `"related"`, `"versions"`.
  static String docFormPanelTab(String docType) => 'docForm.panelTab.$docType';

  /// Journal filter mode of a document type (or `all`):
  /// `{"mode": "period"|"custom", "from": …, "to": …}`.
  static String journalFilter(String typeOrAll) => 'journal.filter.$typeOrAll';

  /// One-time hint «Демо-рік 2025 закрито…» on the dashboard.
  static const hintDemoClosedYear = 'hint.demoClosedYear';

  /// Prefixes of the layout preferences kept by [LayoutPrefs].
  static const layoutPrefixes = [
    'split.',
    'sort.',
    'cols.',
    'view.',
    'docForm.',
    'journal.',
    'hint.',
    'audit.',
  ];

  static bool isLayoutKey(String key) =>
      layoutPrefixes.any((p) => key.startsWith(p));
}

/// `ui.prefs.get` / `ui.prefs.set`: preferences stored in the database itself,
/// so they survive a port change, a database switch and a restart, and the
/// organization id of one database never leaks into another.
///
/// Older servers lack these methods; the client then keeps the preferences in
/// browser storage only ([KeyValueStore]).
class UiPrefsApi {
  const UiPrefsApi(this.rpc);

  final Rpc rpc;

  /// All preferences of the database, or `null` if the server does not support
  /// them.
  Future<JsonMap?> load() async {
    try {
      final result = asJsonMap(await rpc.call('ui.prefs.get'), 'ui.prefs.get');
      // `{values: {…}}`.
      final nested = result['values'];
      return nested is Map ? asJsonMap(nested) : result;
    } on RpcException catch (e) {
      if (e.code == RpcErrorCode.methodNotFound) return null;
      rethrow;
    }
  }

  /// Saves one preference; returns `false` if the server did not accept it.
  /// Failures are not shown to the user: the value is already applied locally
  /// and kept in browser storage.
  Future<bool> set(String key, Object? value) async {
    try {
      await rpc.call('ui.prefs.set', {
        'values': {key: value},
      });
      return true;
    } on RpcException {
      // Older server or a transient failure: the local copy is enough.
      return false;
    }
  }
}

final uiPrefsApiProvider = Provider<UiPrefsApi>(
  (ref) => UiPrefsApi(ref.watch(rpcProvider)),
);

/// Preferences of the open database; `null` with an older server. Invalidate
/// after switching or resetting the database.
final serverPrefsProvider = FutureProvider<JsonMap?>((ref) async {
  try {
    return await ref.watch(uiPrefsApiProvider).load();
  } on Object {
    // Unreachable server: the shell shows the connection state anyway.
    return null;
  }
});

/// «Адміністрування → Налаштування інтерфейсу».
class InterfacePrefs {
  const InterfacePrefs({
    this.showAllSections = false,
    this.showTechCodes = false,
    this.notifyOthers = true,
    this.stayAfterPost = false,
    this.navCollapsed = true,
  });

  /// Shows the sections the organization does not use (greyed out).
  final bool showAllSections;

  /// Shows the «Код» column of reports and catalogs (developer view).
  final bool showTechCodes;

  /// Tells about the changes other users make to the open document or
  /// catalog item and to the documents of the journal.
  final bool notifyOthers;

  /// If set, the main key of a document form (Ctrl+Enter) posts (saves, for a
  /// type that is not posted) and keeps the form open to show the result, as
  /// «Провести» (Ctrl+Shift+Enter) does; «Провести і закрити» is then an entry
  /// of «⋮».
  final bool stayAfterPost;

  /// The side panel of a wide window is not pinned: it stands as the strip of
  /// icons, and «☰» opens it over the page. So it starts; a user who pins the
  /// whole panel keeps it.
  final bool navCollapsed;

  InterfacePrefs copyWith({
    bool? showAllSections,
    bool? showTechCodes,
    bool? notifyOthers,
    bool? stayAfterPost,
    bool? navCollapsed,
  }) => InterfacePrefs(
    showAllSections: showAllSections ?? this.showAllSections,
    showTechCodes: showTechCodes ?? this.showTechCodes,
    notifyOthers: notifyOthers ?? this.notifyOthers,
    stayAfterPost: stayAfterPost ?? this.stayAfterPost,
    navCollapsed: navCollapsed ?? this.navCollapsed,
  );
}

final interfacePrefsProvider =
    NotifierProvider<InterfacePrefsNotifier, InterfacePrefs>(
      InterfacePrefsNotifier.new,
    );

class InterfacePrefsNotifier extends Notifier<InterfacePrefs> {
  static const _allKey = 'ui.showAllSections';
  static const _codesKey = 'ui.showTechCodes';
  static const _notifyKey = 'ui.notifyOthers';
  static const _stayKey = 'ui.stayAfterPost';
  static const _navKey = 'ui.navCollapsed';

  @override
  InterfacePrefs build() {
    final store = ref.watch(keyValueStoreProvider);
    return InterfacePrefs(
      showAllSections: store.getString(_allKey) == 'true',
      showTechCodes: store.getString(_codesKey) == 'true',
      notifyOthers: store.getString(_notifyKey) != 'false',
      stayAfterPost: store.getString(_stayKey) == 'true',
      navCollapsed: store.getString(_navKey) != 'false',
    );
  }

  Future<void> setNavCollapsed(bool value) async {
    state = state.copyWith(navCollapsed: value);
    await ref.read(keyValueStoreProvider).setString(_navKey, '$value');
    unawaited(ref.read(uiPrefsApiProvider).set(UiPrefKeys.navCollapsed, value));
  }

  Future<void> setStayAfterPost(bool value) async {
    state = state.copyWith(stayAfterPost: value);
    await ref.read(keyValueStoreProvider).setString(_stayKey, '$value');
    unawaited(
      ref.read(uiPrefsApiProvider).set(UiPrefKeys.stayAfterPost, value),
    );
  }

  Future<void> setNotifyOthers(bool value) async {
    state = state.copyWith(notifyOthers: value);
    await ref.read(keyValueStoreProvider).setString(_notifyKey, '$value');
    unawaited(ref.read(uiPrefsApiProvider).set(UiPrefKeys.notifyOthers, value));
  }

  Future<void> setShowAllSections(bool value) async {
    state = state.copyWith(showAllSections: value);
    await ref.read(keyValueStoreProvider).setString(_allKey, '$value');
    unawaited(
      ref.read(uiPrefsApiProvider).set(UiPrefKeys.showAllSections, value),
    );
  }

  Future<void> setShowTechCodes(bool value) async {
    state = state.copyWith(showTechCodes: value);
    await ref.read(keyValueStoreProvider).setString(_codesKey, '$value');
    unawaited(
      ref.read(uiPrefsApiProvider).set(UiPrefKeys.showTechCodes, value),
    );
  }

  /// Applies values loaded from the database without writing them back.
  void restore(JsonMap prefs) {
    final r = JsonReader(prefs);
    state = InterfacePrefs(
      showAllSections: r.boolOr(
        UiPrefKeys.showAllSections,
        state.showAllSections,
      ),
      showTechCodes: r.boolOr(UiPrefKeys.showTechCodes, state.showTechCodes),
      notifyOthers: r.boolOr(UiPrefKeys.notifyOthers, state.notifyOthers),
      stayAfterPost: r.boolOr(UiPrefKeys.stayAfterPost, state.stayAfterPost),
      navCollapsed: r.boolOr(UiPrefKeys.navCollapsed, state.navCollapsed),
    );
  }
}

/// Layout preferences: divider positions, table sorts, the last panel tab,
/// journal filters, one-time hints. Any key with a prefix in
/// [UiPrefKeys.layoutPrefixes] (`[A-Za-z0-9._-]`, ≤ 100 characters).
///
/// A value is written to the database (`ui.prefs.set`) and cached in browser
/// storage ([KeyValueStore], key `ui.pref.<key>`), so it is available before
/// `ui.prefs.get` responds and with an older server. Values loaded from the
/// database replace the cache ([LayoutPrefs.restore], called by the shell).
/// From then on the cache is not read: every database of this browser shares
/// it, so a key the database lacks has the default.
///
/// Read with `ref.read(layoutPrefsProvider.notifier).get(key)`; widgets that
/// must follow a value restored after they start watch
/// `layoutPrefsProvider.select((m) => m[key])`.
final layoutPrefsProvider = NotifierProvider<LayoutPrefs, Map<String, Object?>>(
  LayoutPrefs.new,
);

class LayoutPrefs extends Notifier<Map<String, Object?>> {
  /// Browser-storage prefix of the cached values (`ui.pref.<key>`).
  static const cachePrefix = 'ui.pref.';

  KeyValueStore get _store => ref.read(keyValueStoreProvider);

  /// Set once the values of the open database have arrived ([restore]): from
  /// then on the database is the only source and the browser cache is not
  /// consulted. Every database opened in this browser shares the cache, so a
  /// key this database lacks must not fall back to another database's value (a
  /// sort or a collapsed postings panel chosen elsewhere).
  bool _restoredFromBase = false;

  /// Keys served from the browser cache before [restore]; [restore] drops from
  /// the cache those the database does not have.
  final Set<String> _servedFromCache = {};

  /// Values set or restored in this session (before [restore] the rest is
  /// read lazily from the browser storage by [get]).
  @override
  Map<String, Object?> build() {
    // `ref.invalidate` (switching the database) starts over with the cache.
    _restoredFromBase = false;
    _servedFromCache.clear();
    return const {};
  }

  /// Whether the values of the open database have been applied.
  bool get restoredFromBase => _restoredFromBase;

  /// The value of [key]: this session's or, before the database has responded,
  /// the cached one; otherwise `null`.
  Object? get(String key) {
    if (state.containsKey(key)) return state[key];
    if (_restoredFromBase) return null;
    final raw = _store.getString('$cachePrefix$key');
    if (raw == null) return null;
    _servedFromCache.add(key);
    try {
      return jsonDecode(raw);
    } on FormatException {
      return null;
    }
  }

  /// Stores [value] for [key] in the database and in the browser cache.
  void set(String key, Object? value) {
    state = {...state, key: value};
    unawaited(_cache(key, value));
    unawaited(ref.read(uiPrefsApiProvider).set(key, value));
  }

  /// Applies the layout values loaded from the database without writing them
  /// back to the server. [prefs] holds **all** values of the database
  /// (`ui.prefs.get`): afterwards a key it lacks reads as `null` (the default),
  /// not as the browser cache of another database.
  void restore(JsonMap prefs) {
    final next = {...state};
    var changed = false;
    for (final e in prefs.entries) {
      if (!UiPrefKeys.isLayoutKey(e.key)) continue;
      if (next.containsKey(e.key) && _same(next[e.key], e.value)) continue;
      next[e.key] = e.value;
      changed = true;
      unawaited(_cache(e.key, e.value));
    }
    for (final key in _servedFromCache) {
      if (prefs.containsKey(key) || state.containsKey(key)) continue;
      unawaited(_store.remove('$cachePrefix$key'));
    }
    _servedFromCache.clear();
    _restoredFromBase = true;
    if (changed) state = next;
  }

  static bool _same(Object? a, Object? b) => jsonEncode(a) == jsonEncode(b);

  Future<void> _cache(String key, Object? value) => value == null
      ? _store.remove('$cachePrefix$key')
      : _store.setString('$cachePrefix$key', jsonEncode(value));
}
