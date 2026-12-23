import 'package:oblik/core/json.dart';

/// The rules of a field as `engine::usecase::meta_schema::field_rules`
/// writes them.
Object fieldRules(JsonMap f, {required bool required}) {
  final kind = f['kind'] as String? ?? 'STRING';
  final Object rule = switch (kind) {
    'STRING' || 'TEXT' => 'string',
    'INT' => 'integer',
    'DECIMAL' => 'number',
    'AMOUNT' ||
    'QTY' ||
    'PRICE' ||
    'RATE' ||
    'DATE' ||
    'PERIOD' => kind.toLowerCase(),
    'BOOL' => 'boolean',
    'ENUM' => {
      'one_of': [
        for (final v in (f['enumValues'] as List? ?? const []))
          (v as Map)['value'],
      ],
    },
    'REF' => 'uuid',
    'ACCOUNT' => 'account',
    _ => 'string',
  };
  return [if (kind != 'BOOL') 'trim', if (required) 'required', rule];
}

JsonMap _object(List<Object?> fields, bool post) => {
  for (final f in fields.cast<JsonMap>())
    f['name'] as String: fieldRules(f, required: post && f['required'] == true),
};

Object _nested(JsonMap fields) =>
    fields.isEmpty ? 'any_object' : {'nested_object': fields};

/// `meta.documentTypes[]` with the `livr` the server publishes.
JsonMap withDocumentLivr(JsonMap meta) {
  JsonMap schema(bool post) => {
    'id': 'uuid',
    'type': ['required', 'string'],
    'org': ['required', 'uuid'],
    'number': 'string',
    'date': ['required', 'date'],
    'seq': 'integer',
    'status': {
      'one_of': ['DRAFT', 'POSTED'],
    },
    'deletionMark': 'boolean',
    'version': 'integer',
    'basedOn': 'uuid',
    'comment': 'string',
    'totals': 'any_object',
    'header': _nested(_object(meta['fields'] as List? ?? const [], post)),
    'tables': _nested({
      for (final t in (meta['tables'] as List? ?? const []).cast<JsonMap>())
        t['name'] as String: {
          'list_of_objects': _object(t['fields'] as List? ?? const [], post),
        },
    }),
  };
  return {
    ...meta,
    'livr': {'save': schema(false), 'post': schema(true)},
  };
}
