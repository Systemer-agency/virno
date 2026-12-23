// Rebuilds the full OpenRPC document from what `rpc.discover` returns.
//
// `rpc.discover` gives each schema that repeats once: in `components.schemas`
// under a name with a prefix of [sharedPrefixes], with a `$ref` in each place
// (an enumeration shared by fields with different titles goes through
// `allOf: [{$ref}]` next to the field's own keys). [expandSharedSchemas] puts
// them back, as `openrpc::compact::expand` of the backend does. The result is
// the document that `api.method` and `api.schema` serve parts of, key for key
// and in the same order.
import 'dart:convert';

import 'package:oblik/core/json.dart';

/// The name prefixes of the shared schemas.
const sharedPrefixes = ['field:', 'enum:', 'param:', 'result:', 'type:'];

const _ref = '#/components/schemas/';

bool _isShared(String name) => sharedPrefixes.any(name.startsWith);

/// [doc] (`rpc.discover`) with every shared schema put back.
JsonMap expandSharedSchemas(JsonMap doc) {
  final out = asJsonMap(jsonDecode(jsonEncode(doc)));
  out.remove('x-sharedSchemas');
  final components = out['components'];
  final shared = <String, Object?>{};
  if (components is Map && components['schemas'] is Map) {
    final schemas = components['schemas'] as Map;
    for (final name in [...schemas.keys.whereType<String>()]) {
      if (_isShared(name)) shared[name] = schemas.remove(name);
    }
    for (final key in [...schemas.keys]) {
      schemas[key] = _inline(schemas[key], _Pos.schema, shared);
    }
  }
  final methods = out['methods'];
  if (methods is List) {
    for (final m in methods.whereType<Map<String, Object?>>()) {
      final params = m['params'];
      if (params is List) {
        for (final p in params.whereType<Map<String, Object?>>()) {
          if (p.containsKey('schema')) {
            p['schema'] = _inline(p['schema'], _Pos.schema, shared);
          }
        }
      }
      final result = m['result'];
      if (result is Map && result.containsKey('schema')) {
        result['schema'] = _inline(result['schema'], _Pos.schema, shared);
      }
    }
  }
  return out;
}

enum _Pos { schema, map, list, other }

_Pos _child(String key, Object? value) => switch (key) {
  'properties' || 'patternProperties' || 'definitions' => _Pos.map,
  'allOf' || 'anyOf' || 'oneOf' => _Pos.list,
  'items' when value is List => _Pos.list,
  'items' ||
  'additionalProperties' ||
  'additionalItems' ||
  'contains' ||
  'propertyNames' ||
  'not' ||
  'if' ||
  'then' ||
  'else' => _Pos.schema,
  _ => _Pos.other,
};

/// The shared schema a bare `{$ref}` names.
String? _sharedRef(Object? v) {
  if (v is! Map || v.length != 1) return null;
  final ref = v[r'$ref'];
  if (ref is! String || !ref.startsWith(_ref)) return null;
  final name = ref.substring(_ref.length);
  return _isShared(name) ? name : null;
}

Object? _inline(Object? v, _Pos pos, Map<String, Object?> shared) {
  switch (pos) {
    case _Pos.schema:
      final name = _sharedRef(v);
      if (name != null && shared.containsKey(name)) {
        return _inline(jsonDecode(jsonEncode(shared[name])), pos, shared);
      }
      if (v is! Map) return v;
      final merged = <String, Object?>{};
      for (final e in v.entries) {
        final key = '${e.key}';
        if (key == 'allOf' && e.value is List) {
          final rest = <Object?>[];
          for (final item in e.value as List) {
            final n = _sharedRef(item);
            if (n != null && shared.containsKey(n)) {
              final body = _inline(
                jsonDecode(jsonEncode(shared[n])),
                _Pos.schema,
                shared,
              );
              if (body is Map) {
                for (final b in body.entries) {
                  merged['${b.key}'] = b.value;
                }
              }
            } else {
              rest.add(item);
            }
          }
          if (rest.isNotEmpty) merged[key] = _inline(rest, _Pos.list, shared);
          continue;
        }
        merged[key] = _inline(e.value, _child(key, e.value), shared);
      }
      return merged;
    case _Pos.map:
      if (v is! Map) return v;
      return {
        for (final e in v.entries)
          '${e.key}': _inline(e.value, _Pos.schema, shared),
      };
    case _Pos.list:
      if (v is! List) return v;
      return [for (final e in v) _inline(e, _Pos.schema, shared)];
    case _Pos.other:
      return v;
  }
}
