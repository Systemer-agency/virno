/// Enum values in the API (naming standard): every protocol enum value and
/// every `FieldMeta.enumValues` value is UPPER_SNAKE_CASE (`SALE`, `LOW_VALUE`,
/// `NOT_SUBMITTED`).
///
/// A Dart enum whose values the server sends or reads maps to the API form with
/// [wireName] (`.wire`) and back with [parseWire], so no enum keeps its own
/// table of strings. The closed lists the server declares are generated from
/// `rpc.discover` (`models/server_enums.g.dart`): they are [ServerEnum]s and
/// carry the server's own codes.
library;

final _wordStart = RegExp(r'(?<=[a-z0-9])(?=[A-Z])');

/// UPPER_SNAKE_CASE of a camelCase Dart identifier: `notSubmitted` →
/// `NOT_SUBMITTED`, `class9` → `CLASS9`. A trailing `_` that dodges a
/// keyword (`int_`, `bool_`, `in_`) is dropped: `INT`, `BOOL`, `IN`.
String upperSnake(String name) {
  final bare = name.endsWith('_') ? name.substring(0, name.length - 1) : name;
  return bare.split(_wordStart).join('_').toUpperCase();
}

/// An enum generated from a closed list of the server
/// (`models/server_enums.g.dart`): [wire] is the code as the server writes it
/// (`NOT_FILED`, or `singleTax1` for a list in camelCase), not a spelling of
/// the Dart name.
abstract interface class ServerEnum implements Enum {
  String get wire;
}

/// The wire value of [value]: the code of a [ServerEnum], else [upperSnake]
/// of its Dart name.
String wireName(Enum value) =>
    value is ServerEnum ? value.wire : upperSnake(value.name);

/// `value.wire` for any enum (`FieldKind.int_.wire == 'INT'`).
extension WireEnum on Enum {
  String get wire => wireName(this);
}

/// The value of [values] whose wire form is [wire], or `null` for an unknown or
/// missing value, so a newer server degrades the client instead of breaking it.
/// [wireOf] overrides [wireName] for an enum whose Dart names do not spell its
/// wire values.
T? parseWire<T extends Enum>(
  Iterable<T> values,
  Object? wire, [
  String Function(T value)? wireOf,
]) {
  if (wire is! String) return null;
  final of = wireOf ?? wireName;
  for (final v in values) {
    if (of(v) == wire) return v;
  }
  return null;
}
