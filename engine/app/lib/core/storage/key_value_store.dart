import 'package:shared_preferences/shared_preferences.dart';

/// Small persistent key-value store for UI preferences (server URL, selected
/// organization, working period).
abstract interface class KeyValueStore {
  String? getString(String key);
  Future<void> setString(String key, String value);
  Future<void> remove(String key);
}

/// Non-persistent store: default for tests and a safe fallback.
class MemoryKeyValueStore implements KeyValueStore {
  MemoryKeyValueStore([Map<String, String>? initial]) : _values = {...?initial};

  final Map<String, String> _values;

  @override
  String? getString(String key) => _values[key];

  @override
  Future<void> setString(String key, String value) async =>
      _values[key] = value;

  @override
  Future<void> remove(String key) async => _values.remove(key);
}

/// `shared_preferences` backed store (localStorage on web, a JSON file on
/// linux desktop).
class SharedPreferencesStore implements KeyValueStore {
  SharedPreferencesStore(this._prefs);

  static Future<SharedPreferencesStore> open() async => SharedPreferencesStore(
    await SharedPreferencesWithCache.create(
      cacheOptions: const SharedPreferencesWithCacheOptions(),
    ),
  );

  final SharedPreferencesWithCache _prefs;

  @override
  String? getString(String key) => _prefs.getString(key);

  @override
  Future<void> setString(String key, String value) =>
      _prefs.setString(key, value);

  @override
  Future<void> remove(String key) => _prefs.remove(key);
}

/// Keys used by the foundation. Features should prefix their own keys with
/// the feature name (e.g. `vat.lastPeriod`).
abstract final class StoreKeys {
  static const serverUrl = 'core.serverUrl';

  /// The access token of the local clients the embedded web client got
  /// from the address the program opened (`core/rpc/local_token.dart`).
  static const localToken = 'core.localToken';
  static const organization = 'session.organization';
  static const period = 'session.period';

  /// Colour theme of the client (`AppThemeVariant.name`).
  static const themeVariant = 'ui.theme';

  /// Density of the tables (`DsDensity.name`).
  static const tableDensity = 'ui.density';
}
