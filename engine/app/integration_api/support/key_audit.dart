// Which keys of the server's JSON the client models actually read.
//
// A decoded JSON tree is wrapped ([KeyAudit.wrap]) and handed to the model's
// `fromJson`; every key the model looks up is recorded. [KeyAudit.unread]
// then lists the keys nobody asked for — attributes the server publishes
// and the client does not know yet. «Known» is therefore what `fromJson`
// reads, not a list kept by hand.
//
// An object the model takes whole — a default value, a LIVR schema, the
// `sets` of an enum value — is a payload: none of its keys is looked up, so
// it is not audited. Copying or iterating an object reads all its keys.
import 'dart:collection';

import 'package:oblik/core/json.dart';

class KeyAudit {
  /// [dynamicKeys] are the paths of objects whose keys are data, not
  /// attributes (`fieldStates`: the keys are field paths); such keys are
  /// written as `*`.
  KeyAudit({this.dynamicKeys = const {}});

  final Set<String> dynamicKeys;
  final _nodes = <_AuditMap>[];

  /// [value] with every object under it recording its lookups; [path] names
  /// it in the report (`documentTypes[]`).
  Object? wrap(Object? value, String path) {
    if (value is Map) {
      final dynamic = dynamicKeys.contains(path);
      final node = _AuditMap(path, {
        for (final e in value.entries)
          e.key.toString(): wrap(
            e.value,
            dynamic ? '$path.*' : '$path.${e.key}',
          ),
      }, audited: !dynamic);
      _nodes.add(node);
      return node;
    }
    if (value is List) return [for (final v in value) wrap(v, '$path[]')];
    return value;
  }

  /// [wrap] of a JSON object.
  JsonMap wrapMap(JsonMap value, String path) => asJsonMap(wrap(value, path));

  /// Keys present in the wrapped JSON that no model read, as paths without
  /// indexes (`documentTypes[].fields[].unitOf`), sorted. A key whose path
  /// ends with one of [ignore] is left out.
  List<String> unread({Iterable<String> ignore = const []}) {
    final out = <String>{};
    for (final n in _nodes) {
      if (!n.audited || n.read.isEmpty) continue;
      for (final key in n.inner.keys) {
        if (n.read.contains(key)) continue;
        final path = '${n.path}.$key';
        if (ignore.any(path.endsWith)) continue;
        out.add(path);
      }
    }
    return out.toList()..sort();
  }

  /// Every key the models read, by path without indexes: what the audit
  /// covered (a test checks it is not vacuous).
  Set<String> get seen => {
    for (final n in _nodes)
      for (final key in n.read)
        if (n.inner.containsKey(key)) '${n.path}.$key',
  };
}

class _AuditMap extends MapBase<String, Object?> {
  _AuditMap(this.path, this.inner, {required this.audited});

  final String path;
  final Map<String, Object?> inner;
  final bool audited;
  final read = <String>{};

  @override
  Object? operator [](Object? key) {
    if (key is String) read.add(key);
    return inner[key];
  }

  @override
  bool containsKey(Object? key) {
    if (key is String) read.add(key);
    return inner.containsKey(key);
  }

  @override
  void operator []=(String key, Object? value) => inner[key] = value;

  @override
  void clear() => inner.clear();

  @override
  Iterable<String> get keys => inner.keys;

  @override
  Object? remove(Object? key) => inner.remove(key);
}
