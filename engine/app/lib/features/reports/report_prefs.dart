import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/storage/key_value_store.dart';
import '../../core/ui_prefs.dart';

/// Store keys of the reports feature (local to this browser / desktop).
abstract final class ReportStoreKeys {
  /// Favourites of an older client, or with an older server without `ui.prefs`;
  /// with `ui.prefs` they are moved into the database once.
  static const favourites = 'reports.favourites';
  static const variants = 'reports.variants';
}

/// Parameters that describe the reporting interval.
const reportIntervalKeys = {'from', 'to', 'date', 'period', 'year'};

/// Organization parameter and its representation: never stored in a
/// variant, a variant applies to whichever organization is active.
const _orgKeys = {'org', r'org$'};

/// Named set of report parameters saved by the user.
class ReportVariant {
  const ReportVariant({
    required this.name,
    required this.params,
    this.withInterval = false,
  });

  factory ReportVariant.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ReportVariant(
      name: r.requireString('name'),
      params: deepCopyMap(r.mapOr('params')),
      withInterval: r.boolOr('withInterval', false),
    );
  }

  final String name;
  final JsonMap params;

  /// The variant fixes the interval; otherwise the current one is kept.
  final bool withInterval;

  JsonMap toJson() => {
    'name': name,
    'params': params,
    'withInterval': withInterval,
  };
}

/// Parameters of [current] worth saving in a variant: everything except the
/// organization and, unless [withInterval], the interval.
JsonMap variantParams(JsonMap current, {required bool withInterval}) => {
  for (final e in current.entries)
    if (!_orgKeys.contains(e.key) &&
        (withInterval || !reportIntervalKeys.contains(e.key)) &&
        e.value != null)
      e.key: deepCopyJson(e.value),
};

/// Parameters after applying [variant] to [current]: the organization (and
/// the interval, if the variant does not fix one) stay; every other
/// parameter comes from the variant, so options it does not set are reset.
JsonMap applyVariant(JsonMap current, ReportVariant variant) => {
  for (final e in current.entries)
    if (_orgKeys.contains(e.key) ||
        (!variant.withInterval && reportIntervalKeys.contains(e.key)))
      e.key: e.value,
  ...deepCopyMap(variant.params),
};

/// Favourite reports and saved parameter variants.
class ReportPrefs {
  const ReportPrefs({this.favourites = const [], this.variants = const {}});

  /// Report codes in the order they were starred.
  final List<String> favourites;

  /// Variants by report code, in saving order.
  final Map<String, List<ReportVariant>> variants;

  bool isFavourite(String code) => favourites.contains(code);

  List<ReportVariant> variantsOf(String code) => variants[code] ?? const [];
}

final reportPrefsProvider = NotifierProvider<ReportPrefsNotifier, ReportPrefs>(
  ReportPrefsNotifier.new,
);

/// Favourites belong to the user and are stored in the database (`ui.prefs` key
/// `favoriteReports`), so they are the same on every computer and browser and
/// survive logout and login. The favourites an older client kept in this
/// browser (`reports.favourites`) are moved into the database once: they join
/// the database's list, and the local key is cleared only after the server has
/// accepted the list. With an older server (no `ui.prefs`), or while the
/// preferences load, the browser copy is used.
///
/// The browser's saved parameter variants are the legacy store that
/// `paramVariantsMigrationProvider` moves.
class ReportPrefsNotifier extends Notifier<ReportPrefs> {
  KeyValueStore get _store => ref.read(keyValueStoreProvider);

  /// The list this session wrote over [_writtenOver] (the database preferences
  /// as loaded): a rebuild before they load again keeps it. A new load (another
  /// database, another user) drops it.
  List<String>? _written;
  JsonMap? _writtenOver;

  /// The database preferences; `null` while they load or with an older server.
  JsonMap? _server;

  bool _migrating = false;

  @override
  ReportPrefs build() {
    final store = ref.watch(keyValueStoreProvider);
    final server = ref.watch(serverPrefsProvider).value;
    _server = server;
    final local = _readFavourites(store.getString(ReportStoreKeys.favourites));
    final variants = _readVariants(store.getString(ReportStoreKeys.variants));
    if (server == null) {
      return ReportPrefs(favourites: local, variants: variants);
    }
    final written = identical(server, _writtenOver) ? _written : null;
    final stored = written ?? _favouritesOf(server[UiPrefKeys.favoriteReports]);
    final favourites = [
      ...stored,
      for (final code in local)
        if (!stored.contains(code)) code,
    ];
    if (local.isNotEmpty) _migrate(favourites);
    return ReportPrefs(favourites: favourites, variants: variants);
  }

  static List<String> _favouritesOf(Object? value) => [
    if (value is List)
      for (final v in value)
        if (v is String && v.isNotEmpty) v,
  ];

  /// Damaged or foreign data is ignored: preferences must never break the
  /// reports section.
  static List<String> _readFavourites(String? raw) {
    if (raw == null) return const [];
    try {
      return _favouritesOf(jsonDecode(raw));
    } on FormatException {
      return const [];
    }
  }

  static Map<String, List<ReportVariant>> _readVariants(String? raw) {
    if (raw == null) return const {};
    try {
      final map = asJsonMap(jsonDecode(raw));
      return {
        for (final e in map.entries)
          e.key: [
            for (final v in asJsonList(e.value))
              if (v is Map) ReportVariant.fromJson(asJsonMap(v)),
          ],
      };
    } on FormatException {
      return const {};
    }
  }

  /// Moves this browser's favourites into the database; [merged] is the
  /// database's list including them. It runs after a frame, because a provider
  /// cannot be changed while another is building.
  void _migrate(List<String> merged) {
    if (_migrating) return;
    _migrating = true;
    final over = _server;
    unawaited(
      Future<void>(() async {
        try {
          final saved = await ref
              .read(uiPrefsApiProvider)
              .set(UiPrefKeys.favoriteReports, merged);
          if (!ref.mounted || !saved) return;
          // A star given while the move was in progress is newer, so its list
          // (written over the same preferences) stays.
          if (!identical(_writtenOver, over)) {
            _written = merged;
            _writtenOver = over;
          }
          await _store.remove(ReportStoreKeys.favourites);
        } on Object {
          // If the server is unreachable, the local list stays for the next
          // start.
        } finally {
          _migrating = false;
        }
      }),
    );
  }

  void toggleFavourite(String code) {
    final list = [...state.favourites];
    if (!list.remove(code)) list.add(code);
    state = ReportPrefs(favourites: list, variants: state.variants);
    final server = _server;
    if (server == null) {
      unawaited(_store.setString(ReportStoreKeys.favourites, jsonEncode(list)));
      return;
    }
    _written = list;
    _writtenOver = server;
    unawaited(_saveStar(list));
  }

  /// Writes [list] into the database. The list already includes this browser's
  /// favourites (the build joined them), so once the server accepts it they
  /// have moved: the local key is removed, and a browser favourite removed by
  /// this star does not come back at the next build after a failed move.
  Future<void> _saveStar(List<String> list) async {
    try {
      final saved = await ref
          .read(uiPrefsApiProvider)
          .set(UiPrefKeys.favoriteReports, list);
      if (!saved || !ref.mounted) return;
      if (_store.getString(ReportStoreKeys.favourites) != null) {
        await _store.remove(ReportStoreKeys.favourites);
      }
    } on Object {
      // If the server is unreachable, the star stays for this session.
    }
  }

  /// Saves [variant] for [code], replacing a variant with the same name
  /// (compared case-insensitively, ignoring surrounding spaces).
  void saveVariant(String code, ReportVariant variant) {
    final key = _nameKey(variant.name);
    final list = [
      for (final v in state.variantsOf(code))
        if (_nameKey(v.name) != key) v,
      variant,
    ];
    _setVariants(code, list);
  }

  void deleteVariant(String code, String name) {
    final key = _nameKey(name);
    _setVariants(code, [
      for (final v in state.variantsOf(code))
        if (_nameKey(v.name) != key) v,
    ]);
  }

  static String _nameKey(String name) => name.trim().toLowerCase();

  void _setVariants(String code, List<ReportVariant> list) {
    final all = {...state.variants};
    if (list.isEmpty) {
      all.remove(code);
    } else {
      all[code] = list;
    }
    state = ReportPrefs(favourites: state.favourites, variants: all);
    unawaited(
      _store.setString(
        ReportStoreKeys.variants,
        jsonEncode({
          for (final e in all.entries)
            e.key: [for (final v in e.value) v.toJson()],
        }),
      ),
    );
  }

  /// Forgets every local variant, since they have moved into the database
  /// (`report.variant.import`).
  void clearVariants() {
    state = ReportPrefs(favourites: state.favourites);
    unawaited(_store.remove(ReportStoreKeys.variants));
  }

  /// Whether a variant named [name] already exists for [code].
  bool hasVariant(String code, String name) {
    final key = _nameKey(name);
    return state.variantsOf(code).any((v) => _nameKey(v.name) == key);
  }
}
