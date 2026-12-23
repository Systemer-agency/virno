/// Helpers for reading loosely typed JSON produced by the ledger server.
///
/// The analyzer runs with `strict-casts`, so every value coming from
/// `jsonDecode` has to be converted explicitly. These helpers are lenient
/// with respect to representation (e.g. numbers sent as strings) but never
/// silently invent data for required fields: [JsonReader.requireString]
/// throws [FormatException] with the offending key.
library;

import 'models/server_notice.dart';

typedef JsonMap = Map<String, Object?>;

/// Converts any decoded JSON object into a `Map<String, Object?>`.
JsonMap asJsonMap(Object? value, [String what = 'object']) {
  if (value is Map<String, Object?>) return value;
  if (value is Map) {
    return value.map((k, v) => MapEntry(k.toString(), v));
  }
  throw FormatException('Очікувався JSON-об\'єкт ($what), отримано: $value');
}

/// Converts a decoded JSON array into a list; `null` becomes an empty list.
List<Object?> asJsonList(Object? value, [String what = 'array']) {
  if (value == null) return const [];
  if (value is List<Object?>) return value;
  if (value is List) return List<Object?>.from(value);
  throw FormatException('Очікувався JSON-масив ($what), отримано: $value');
}

/// Deep copy of a JSON value so that edits never alias server data.
Object? deepCopyJson(Object? value) {
  if (value is Map) {
    return <String, Object?>{
      for (final e in value.entries) e.key.toString(): deepCopyJson(e.value),
    };
  }
  if (value is List) return [for (final v in value) deepCopyJson(v)];
  return value;
}

JsonMap deepCopyMap(JsonMap value) => asJsonMap(deepCopyJson(value));

/// Typed accessors over a JSON object.
extension type const JsonReader(JsonMap map) {
  Object? operator [](String key) => map[key];

  bool has(String key) => map.containsKey(key) && map[key] != null;

  String requireString(String key) {
    final v = map[key];
    if (v == null) throw FormatException('Відсутнє обов\'язкове поле «$key»');
    return v.toString();
  }

  String? optString(String key) {
    final v = map[key];
    if (v == null) return null;
    return v.toString();
  }

  String stringOr(String key, String fallback) => optString(key) ?? fallback;

  bool boolOr(String key, bool fallback) {
    final v = map[key];
    if (v is bool) return v;
    if (v is num) return v != 0;
    if (v is String) return v == 'true' || v == '1';
    return fallback;
  }

  int? optInt(String key) {
    final v = map[key];
    if (v is int) return v;
    if (v is num) return v.toInt();
    if (v is String) return int.tryParse(v);
    return null;
  }

  int intOr(String key, int fallback) => optInt(key) ?? fallback;

  /// Decimal values travel as strings; numbers are accepted for robustness
  /// and converted via their exact textual form.
  String? optDecimal(String key) {
    final v = map[key];
    if (v == null) return null;
    if (v is String) return v;
    if (v is int) return v.toString();
    return v.toString();
  }

  JsonMap mapOr(String key) {
    final v = map[key];
    if (v == null) return <String, Object?>{};
    return asJsonMap(v, key);
  }

  JsonMap? optMap(String key) {
    final v = map[key];
    if (v == null) return null;
    return asJsonMap(v, key);
  }

  List<Object?> list(String key) => asJsonList(map[key], key);

  List<JsonMap> mapList(String key) => [
    for (final v in list(key)) asJsonMap(v, key),
  ];

  /// The notices of a server catalogue in the field `key`
  /// (`{field, message, code, cause, fix}`, [ServerNotice]).
  List<ServerNotice> notices(String key) => [
    for (final m in mapList(key)) ServerNotice.fromJson(m),
  ];

  List<String> stringList(String key) => [
    for (final v in list(key))
      if (v != null) v.toString(),
  ];
}
