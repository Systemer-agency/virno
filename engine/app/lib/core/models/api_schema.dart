/// An API JSON Schema as a tree of fields: what the «Опис API» screen shows for
/// the params and result of a method, the body of a document, a catalog item or
/// the params of a report.
///
/// The schemas are draft-07 with the project's extensions (`x-enumLabels`,
/// `x-computed`, `x-required`, `x-requiredWhen`, `x-readOnlyWhen`,
/// `x-visibleWhen`, `x-valuesFrom`, `x-livr`, `x-ref` …). [SchemaBuilder]
/// resolves `$ref` against the `components.schemas` of the same answer and
/// turns every rule into words an accountant or an integrator can read; the
/// design system draws the result (`core/ui/ds/schema/schema_tree`).
library;

import 'dart:convert';

import '../json.dart';
import 'condition.dart';
import '../format/plural.dart';
import '../wire_enum.dart';
import 'server_enums.g.dart';

/// What a reference of a document points to (`x-ref.kind` of a schema): a
/// vocabulary of the `x-ref` extension, not a list the server sends; on the
/// wire it is the Dart name in UPPER_SNAKE_CASE (`DOCUMENT_TYPE`).
enum XRefKind { catalog, document, documentType, account }

/// A value of an enumeration with its name (`x-enumLabels`) and, for a
/// `oneOf` of constants, what it means.
class SchemaEnumValue {
  const SchemaEnumValue(this.value, {this.label, this.description});

  final String value;
  final String? label;
  final String? description;
}

/// A field of a schema: a param of a method, a property of an object, the
/// items of a list, a variant of a `oneOf`.
class SchemaNode {
  const SchemaNode({
    required this.name,
    required this.path,
    required this.type,
    this.typeHint,
    this.title,
    this.description,
    this.required = false,
    this.requiredFor,
    this.readOnly = false,
    this.computed = false,
    this.hidden = false,
    this.enumValues = const [],
    this.rules = const [],
    this.link,
    this.linkLabel,
    this.recursive = false,
    this.children = const [],
  });

  /// The name of the field as it travels (`counterparty`, `goods`); `*` for
  /// the other keys of an object, a pattern of keys, «варіант 2».
  final String name;

  /// The path of the field from the root of the tree (`header.counterparty`,
  /// `tables.goods[].qty`), which users copy.
  final String path;

  /// The type in the notation of the API: `Id`, `string`, `Amount | null`,
  /// `array<object>`.
  final String type;

  /// What the named type is: the title and description of a shared component
  /// (`Amount`: «Сума: рядок із крапкою…»).
  final String? typeHint;

  /// The Ukrainian name of the field (`title` of the schema, `summary` of a
  /// param).
  final String? title;
  final String? description;

  /// The field must be sent (`required` of the parent object or of a param).
  final bool required;

  /// What the field is required for, if not always (`x-required` of the field):
  /// «для проведення» of a document (`POST`), or «для елемента» of a catalog,
  /// not for a group (`ITEM`).
  final String? requiredFor;

  /// The server ignores it in a request (`readOnly`).
  final bool readOnly;

  /// The server computes it (`x-computed`).
  final bool computed;

  /// Stored and returned, but never shown to users (`x-hidden`).
  final bool hidden;
  final List<SchemaEnumValue> enumValues;

  /// The field's rules in words: limits, conditions («обов'язкове, коли…»), the
  /// LIVR rules of a param.
  final List<String> rules;

  /// The `ref` of `api.schema` the field leads to: a component the answer
  /// does not carry (`schema:FieldMeta`), the catalog of a reference
  /// (`catalog:counterparty`), the type of a document.
  final String? link;

  /// What [link] opens, in words.
  final String? linkLabel;

  /// Whether the field has the same type as one of its ancestors (`Condition`
  /// inside `Condition`); its fields are then those of the ancestor.
  final bool recursive;
  final List<SchemaNode> children;

  /// The node and every node under it.
  Iterable<SchemaNode> get all sync* {
    yield this;
    for (final c in children) {
      yield* c.all;
    }
  }
}

/// A schema this client cannot read as a tree: the message names the place.
class SchemaFormatException extends FormatException {
  const SchemaFormatException(super.message);
}

/// Builds [SchemaNode] trees from the schemas of one answer of `api.method`
/// or `api.schema`.
class SchemaBuilder {
  SchemaBuilder({this.schemas = const {}, this.maxDepth = 40});

  /// `components.schemas` of an answer (`{components: {schemas: {...}}}`).
  factory SchemaBuilder.ofComponents(Object? components) => SchemaBuilder(
    schemas: components is Map
        ? JsonReader(asJsonMap(components)).mapOr('schemas')
        : const {},
  );

  /// The shared schemas a `$ref` is resolved against, by name.
  final JsonMap schemas;

  /// A tree deeper than this is a schema that refers to itself in a way the
  /// builder did not notice: it fails instead of growing for ever.
  final int maxDepth;

  /// Schemas referred to but not included in the answer, each as the
  /// `api.schema` `ref` that returns it: `schema:<Name>` for a shared schema
  /// (the `deferredSchemas` of the answer), or the key of a body
  /// (`catalog:organization`) for a reference into a type's body.
  final unresolved = <String>{};

  static const _refPrefix = '#/components/schemas/';

  /// The params of a method (its Content Descriptors): one root per param,
  /// with its LIVR rules in words.
  List<SchemaNode> params(List<JsonMap> params) => [
    for (final p in params)
      _node(
        name: JsonReader(p).requireString('name'),
        path: JsonReader(p).requireString('name'),
        schema: p['schema'],
        required: JsonReader(p).boolOr('required', false),
        title: JsonReader(p).optString('summary'),
        description: JsonReader(p).optString('description'),
        livr: p['x-livr'],
        hasLivr: p.containsKey('x-livr'),
        ancestors: const [],
        depth: 0,
      ),
  ];

  /// One root for [schema] named [name] (the result of a method).
  SchemaNode root(String name, Object? schema, {String? title}) => _node(
    name: name,
    path: name,
    schema: schema,
    title: title,
    ancestors: const [],
    depth: 0,
  );

  /// The fields of an object [schema] as tree roots (the body of a document, a
  /// catalog item, the params of a report): the tree starts with the fields,
  /// with no node for the object itself.
  List<SchemaNode> fields(Object? schema) {
    final node = _node(
      name: '',
      path: '',
      schema: schema,
      ancestors: const [],
      depth: 0,
    );
    return node.children;
  }

  /// The table descriptions of a result (`x-tables`: `[{pointer, label,
  /// columns: FieldMeta[]}]`): a root per table with its columns.
  List<SchemaNode> tables(List<JsonMap> tables) => [
    for (final t in tables)
      SchemaNode(
        name: switch (JsonReader(t).stringOr('pointer', '')) {
          '' => '/',
          final p => p,
        },
        path: JsonReader(t).stringOr('pointer', ''),
        type: 'array<object>',
        title: JsonReader(t).optString('label'),
        children: [
          for (final c in JsonReader(t).mapList('columns')) _column(c, t),
        ],
      ),
  ];

  SchemaNode _column(JsonMap column, JsonMap table) {
    final r = JsonReader(column);
    final name = r.requireString('name');
    final kind = r.stringOr('kind', FieldKind.string.wire);
    final refType = r.optString('refType');
    final isDocument =
        RefKind.parse(r.optString('refKind')) == RefKind.document;
    return SchemaNode(
      name: name,
      path: '${JsonReader(table).stringOr('pointer', '')}[].$name',
      type: kind,
      title: r.optString('label'),
      description: r.optString('hint'),
      required: r.boolOr('required', false),
      readOnly: r.boolOr('readOnly', false),
      enumValues: [
        for (final v in r.mapList('enumValues'))
          SchemaEnumValue(
            JsonReader(v).stringOr('value', ''),
            label: JsonReader(v).optString('label'),
          ),
      ],
      rules: [
        if (refType != null)
          isDocument
              ? 'посилання на документ'
              : 'посилання на довідник «$refType»',
      ],
      link: refType == null || isDocument ? null : 'catalog:$refType',
      linkLabel: refType == null || isDocument ? null : 'довідник «$refType»',
    );
  }

  // ---- one node ----------------------------------------------------------

  SchemaNode _node({
    required String name,
    required String path,
    required Object? schema,
    required List<String> ancestors,
    required int depth,
    bool required = false,
    String? title,
    String? description,
    Object? livr,
    bool hasLivr = false,
  }) {
    if (depth > maxDepth) {
      throw SchemaFormatException(
        'Схема «$path» глибша за $maxDepth рівнів: посилання на саму себе?',
      );
    }
    final rules = <String>[];
    final s = _flatten(schema, path, ancestors, rules);
    final map = s.schema;
    final r = JsonReader(map);

    final types = _typesOf(map['type'], path);
    final nullType = types.remove('null');
    var nullable = s.nullable || nullType;
    final enumValues = <SchemaEnumValue>[...s.enumValues];
    if (map['enum'] case final List<Object?> values) {
      final labels = r.mapOr('x-enumLabels');
      for (final v in values) {
        if (v == null) {
          nullable = true;
          continue;
        }
        enumValues.add(
          SchemaEnumValue(_text(v), label: labels[_text(v)]?.toString()),
        );
      }
    }

    final children = <SchemaNode>[];
    String? itemType;
    (String, String)? itemLink;
    if (!s.recursive && !s.deferred) {
      final next = [...ancestors, ?s.refName];
      children.addAll(_propertiesOf(map, path, next, depth));
      if (map['items'] case final List<Object?> positions) {
        // A tuple: each position has its own schema.
        final items = [
          for (final (i, schema) in positions.indexed)
            _node(
              name: '[$i]',
              path: '$path[$i]',
              schema: schema,
              ancestors: next,
              depth: depth + 1,
            ),
        ];
        itemType = items.map((i) => i.type).join(', ');
        children.addAll(items);
      } else if (map.containsKey('items')) {
        final item = _node(
          name: '[ ]',
          path: '$path[]',
          schema: map['items'],
          ancestors: next,
          depth: depth + 1,
        );
        itemType = item.type;
        // If an item is an object, its fields go directly under the list;
        // anything else (a scalar, a list of lists) is named by its type.
        children.addAll(item.children);
        if (item.children.isEmpty) {
          rules.addAll([for (final rule in item.rules) 'елемент: $rule']);
          enumValues.addAll(item.enumValues);
          // What the items are opens from the list itself.
          if (item.link case final link?) itemLink = (link, item.linkLabel!);
        }
      }
      for (final (i, v) in s.variants.indexed) {
        children.add(
          _node(
            name: 'варіант ${i + 1}',
            path: path,
            schema: v,
            ancestors: next,
            depth: depth + 1,
          ),
        );
      }
    }

    _wordsOf(map, rules);
    if (hasLivr) {
      final checks = livrInWords(livr);
      if (checks.isNotEmpty) rules.add('перевірка: ${checks.join('; ')}');
    }

    final link = s.link ?? _linkOf(map) ?? itemLink;
    return SchemaNode(
      name: name,
      path: path,
      type: _typeText(
        s.refName,
        types,
        map,
        nullable: nullable,
        itemType: itemType,
        hasChildren: children.isNotEmpty,
        variants: s.variants.length,
      ),
      typeHint: s.typeHint,
      title: title ?? r.optString('title'),
      description: description ?? r.optString('description'),
      required: required,
      requiredFor: required ? null : _requiredFor(r.optString('x-required')),
      readOnly: r.boolOr('readOnly', false),
      computed: r.boolOr('x-computed', false),
      hidden: r.boolOr('x-hidden', false),
      enumValues: enumValues,
      rules: rules,
      link: link?.$1,
      linkLabel: link?.$2,
      recursive: s.recursive,
      children: children,
    );
  }

  List<SchemaNode> _propertiesOf(
    JsonMap map,
    String path,
    List<String> ancestors,
    int depth,
  ) {
    final r = JsonReader(map);
    final required = r.stringList('required').toSet();
    String under(String name) => path.isEmpty ? name : '$path.$name';
    final out = <SchemaNode>[];
    final properties = map['properties'];
    if (properties != null) {
      for (final e in asJsonMap(properties, '$path.properties').entries) {
        out.add(
          _node(
            name: e.key,
            path: under(e.key),
            schema: e.value,
            required: required.contains(e.key),
            ancestors: ancestors,
            depth: depth + 1,
          ),
        );
      }
    }
    final patterns = map['patternProperties'];
    if (patterns != null) {
      for (final e in asJsonMap(patterns, '$path.patternProperties').entries) {
        out.add(
          _node(
            name: '/${e.key}/',
            path: under('*'),
            schema: e.value,
            title: 'Ключі за шаблоном ${e.key}',
            ancestors: ancestors,
            depth: depth + 1,
          ),
        );
      }
    }
    final additional = map['additionalProperties'];
    if (additional is Map && additional.isNotEmpty) {
      out.add(
        _node(
          name: '*',
          path: under('*'),
          schema: additional,
          title: 'Інші ключі',
          ancestors: ancestors,
          depth: depth + 1,
        ),
      );
    }
    return out;
  }

  // ---- $ref, anyOf / oneOf / allOf ------------------------------------------

  /// Resolves the `$ref` of [schema] and merges its `allOf`, `anyOf` and
  /// `oneOf` where they only mean «or null», «one of these constants» or «all
  /// of these».
  _Flat _flatten(
    Object? schema,
    String path,
    List<String> ancestors,
    List<String> rules,
  ) {
    if (schema == null || schema == true) return _Flat(const {});
    if (schema == false) {
      rules.add('значення не дозволено');
      return _Flat(const {});
    }
    if (schema is! Map) {
      throw SchemaFormatException(
        'Схема «$path» — не об\'єкт JSON Schema: ${jsonEncode(schema)}',
      );
    }
    var map = <String, Object?>{...asJsonMap(schema, path)};
    final flat = _Flat(map);

    final ref = map.remove(r'$ref');
    if (ref != null) {
      final (component, pointer) = _refParts(ref, path);
      final name = pointer.isEmpty
          ? component
          : '$component/${pointer.join('/')}';
      // What `api.schema` takes: the body of a type by its own key
      // (`catalog:organization`), a shared schema as `schema:<Name>`.
      final link = (
        component.contains(':') ? component : 'schema:$component',
        pointer.isEmpty
            ? 'схема «$component»'
            : 'схема «$component» (${pointer.join(' → ')})',
      );
      flat.refName = name;
      final target = _at(schemas[component], pointer, path, name);
      if (ancestors.contains(name)) {
        flat
          ..recursive = true
          ..link = link;
        rules.add('та сама схема «$name», що вище');
      } else if (target == null) {
        unresolved.add(link.$1);
        flat
          ..deferred = true
          ..link = link;
        rules.add('опис — у схемі «$name»');
      } else {
        final inner = _flatten(target, '$path → $name', [
          ...ancestors,
          name,
        ], rules);
        // A scalar component (Id, Date, Amount) is a named type: its
        // description goes into the hint, and the field keeps its own title.
        final own = JsonReader(inner.schema);
        final hint = [
          own.optString('title'),
          own.optString('description'),
        ].nonNulls.join(': ');
        final isObject = inner.schema['properties'] != null;
        flat
          ..typeHint = isObject || hint.isEmpty ? inner.typeHint : hint
          ..nullable = inner.nullable
          ..variants = inner.variants
          ..enumValues = inner.enumValues
          ..recursive = inner.recursive
          ..deferred = inner.deferred
          ..link = inner.link;
        map = {
          ...inner.schema,
          // The title of an object component also names the field.
          if (!isObject) ...{'title': null, 'description': null},
          ...map,
        }..removeWhere((k, v) => v == null && k != 'default' && k != 'const');
        flat.schema = map;
      }
    }

    if (map.remove('allOf') case final List<Object?> all) {
      var conditional = 0;
      for (final (i, member) in all.indexed) {
        if (member is Map && member.containsKey('if')) {
          conditional++;
          continue;
        }
        final inner = _flatten(member, '$path.allOf[$i]', ancestors, rules);
        flat
          ..refName ??= inner.refName
          ..nullable = flat.nullable || inner.nullable;
        map = _merged(map, inner.schema);
      }
      if (conditional > 0) {
        rules.add('умовні правила (if / then): $conditional');
      }
      flat.schema = map;
    }
    if (map.containsKey('if')) {
      rules.add('умовне правило (if / then)');
    }

    for (final key in const ['anyOf', 'oneOf']) {
      final raw = map.remove(key);
      if (raw == null) continue;
      final variants = <Object?>[];
      for (final v in asJsonList(raw, '$path.$key')) {
        if (v is Map && v.length == 1 && v['type'] == 'null') {
          flat.nullable = true;
        } else {
          variants.add(v);
        }
      }
      final constants = _constantsOf(variants);
      if (constants != null) {
        flat.enumValues = [...flat.enumValues, ...constants];
        map.putIfAbsent('type', () => 'string');
      } else if (variants.length == 1) {
        final inner = _flatten(variants.single, path, ancestors, rules);
        flat
          ..refName ??= inner.refName
          ..typeHint ??= inner.typeHint
          ..nullable = flat.nullable || inner.nullable
          ..variants = inner.variants
          ..enumValues = [...flat.enumValues, ...inner.enumValues]
          ..recursive = flat.recursive || inner.recursive
          ..deferred = flat.deferred || inner.deferred
          ..link ??= inner.link;
        map = {...inner.schema, ...map};
      } else {
        flat.variants = variants;
      }
      flat.schema = map;
    }
    return flat;
  }

  /// The component a `$ref` names and the path inside it:
  /// `#/components/schemas/Id` gives `Id`; a reference into the body of a type
  /// (`…/catalog:organization/properties/data`) gives the body and the path.
  (String, List<String>) _refParts(Object? ref, String path) {
    if (ref is! String || !ref.startsWith(_refPrefix)) {
      throw SchemaFormatException(
        'Схема «$path»: посилання ${jsonEncode(ref)} не веде в '
        'components.schemas',
      );
    }
    final parts = ref.substring(_refPrefix.length).split('/');
    return (parts.first, parts.sublist(1));
  }

  /// The schema at [pointer] inside [component]; `null` when the answer
  /// does not carry the component.
  Object? _at(
    Object? component,
    List<String> pointer,
    String path,
    String name,
  ) {
    var at = component;
    for (final key in pointer) {
      if (at == null) return null;
      if (at is! Map || !at.containsKey(key)) {
        throw SchemaFormatException(
          'Схема «$path»: у посиланні «$name» немає частини «$key»',
        );
      }
      at = at[key];
    }
    return at;
  }

  /// The values of a `oneOf` whose variants are all constants or enumerations
  /// of strings (an enumeration with a description per value); `null` if any
  /// variant is something else.
  static List<SchemaEnumValue>? _constantsOf(List<Object?> variants) {
    if (variants.isEmpty) return null;
    final out = <SchemaEnumValue>[];
    for (final v in variants) {
      if (v is! Map) return null;
      final description = v['description']?.toString();
      if (v.containsKey('const')) {
        out.add(SchemaEnumValue(_text(v['const']), description: description));
      } else if (v['enum'] case final List<Object?> values
          when !v.containsKey('properties')) {
        out.addAll([
          for (final e in values)
            if (e != null) SchemaEnumValue(_text(e)),
        ]);
      } else {
        return null;
      }
    }
    return out;
  }

  /// `a` with the members of an `allOf` branch [b]: the properties and the
  /// required names of both.
  static JsonMap _merged(JsonMap a, JsonMap b) {
    final out = <String, Object?>{...b, ...a};
    final pa = a['properties'];
    final pb = b['properties'];
    if (pa is Map && pb is Map) {
      out['properties'] = {...asJsonMap(pb), ...asJsonMap(pa)};
    }
    final ra = a['required'];
    final rb = b['required'];
    if (ra is List && rb is List) out['required'] = {...rb, ...ra}.toList();
    return out;
  }

  // ---- type ---------------------------------------------------------------

  static List<String> _typesOf(Object? type, String path) => switch (type) {
    null => <String>[],
    final String t => [t],
    final List<Object?> l => [for (final t in l) t.toString()],
    _ => throw SchemaFormatException(
      'Схема «$path»: невідомий запис типу ${jsonEncode(type)}',
    ),
  };

  static String _typeText(
    String? refName,
    List<String> types,
    JsonMap map, {
    required bool nullable,
    required String? itemType,
    required bool hasChildren,
    required int variants,
  }) {
    String base;
    if (refName != null) {
      base = refName;
    } else if (types.contains('array') && types.length == 1) {
      base = 'array<${itemType ?? 'any'}>';
    } else if (types.isNotEmpty) {
      base = types.join(' | ');
    } else if (map.containsKey('const')) {
      base = 'const';
    } else if (map.containsKey('enum')) {
      base = 'string';
    } else if (hasChildren && variants == 0) {
      base = 'object';
    } else if (variants > 0) {
      base = 'oneOf';
    } else {
      base = 'any';
    }
    return nullable ? '$base | null' : base;
  }

  // ---- rules in words -------------------------------------------------------

  static void _wordsOf(JsonMap map, List<String> out) {
    final r = JsonReader(map);
    if (map.containsKey('const')) out.add('завжди ${_code(map['const'])}');
    if (map.containsKey('default') && map['default'] != null) {
      out.add('типово: ${_code(map['default'])}');
    }
    if (r.boolOr('x-computed', false)) {
      out.add('рахує сервер: у запиті можна не надсилати');
    } else if (r.boolOr('readOnly', false)) {
      out.add('лише для читання: у запиті не потрібне');
    }
    if (r.boolOr('x-hidden', false)) {
      out.add('службове: зберігається й повертається, людині не показується');
    }
    if (r.optString('format') case final f? when !_plainFormats.contains(f)) {
      out.add('формат: $f');
    }
    if (r.optString('pattern') case final p?) out.add('шаблон: $p');
    final minLength = r.optInt('minLength');
    final maxLength = r.optInt('maxLength');
    if (minLength != null) {
      out.add(
        'не коротше ${counted(minLength, _charsOf.$1, _charsOf.$2, _charsOf.$3)}',
      );
    }
    if (maxLength != null) {
      out.add(
        'не довше ${counted(maxLength, _charsOf.$1, _charsOf.$2, _charsOf.$3)}',
      );
    }
    final min = map['minimum'] ?? map['x-minimum'];
    final max = map['maximum'] ?? map['x-maximum'];
    if (min != null && max != null) {
      out.add('від ${_text(min)} до ${_text(max)}');
    } else if (min != null) {
      out.add('не менше ${_text(min)}');
    } else if (max != null) {
      out.add('не більше ${_text(max)}');
    }
    if (map['exclusiveMinimum'] case final Object v) {
      out.add('більше ${_text(v)}');
    }
    if (r.optInt('x-scale') case final scale?) {
      out.add('знаків після крапки: $scale');
    }
    if (map['x-maxUnits'] case final Object units) {
      out.add('за модулем менше ${_text(units)}');
    }
    final minItems = r.optInt('minItems');
    final maxItems = r.optInt('maxItems');
    if (minItems != null && maxItems != null) {
      out.add(
        minItems == maxItems
            ? 'елементів: $minItems'
            : 'елементів: від $minItems до $maxItems',
      );
    } else if (minItems != null) {
      out.add('елементів: не менше $minItems');
    } else if (maxItems != null) {
      out.add('елементів: не більше $maxItems');
    }
    if (r.optString('contentEncoding') case final e?) out.add('вміст у $e');
    if (r.boolOr('x-multiline', false)) out.add('багаторядковий текст');
    if (r.optString('x-semantic') case final s?) out.add('зміст: $s');
    if (r.optMap('x-valuesFrom') case final from?) {
      out.add(_valuesFrom(JsonReader(from)));
    }
    if (r.optString('x-bodyRef') case final b?) {
      out.add('поля залежать від типу: api.schema {ref: "$b"}');
    }
    if (r.boolOr('x-freeForm', false)) out.add('довільний об\'єкт');
    if (map['x-ref'] case final Map<Object?, Object?> ref) {
      out.add(_refWords(asJsonMap(ref)));
    }
    if (r.optMap('x-party') case final p?) out.add(_partyWords(p));
    if (r.boolOr('x-choice', false)) {
      out.add('вибір обмежено умовами форми: catalog.list {choice}');
    }
    if (r.optMap('x-requiredWhen') case final c?) {
      out.add('обов\'язкове, коли ${conditionInWords(Condition.fromJson(c))}');
    }
    if (r.optMap('x-readOnlyWhen') case final c?) {
      out.add(
        'лише для читання, коли ${conditionInWords(Condition.fromJson(c))}',
      );
    }
    if (r.optMap('x-visibleWhen') case final c?) {
      out.add('показується, коли ${conditionInWords(Condition.fromJson(c))}');
    }
    switch (map['additionalProperties']) {
      case true:
        out.add('приймає й інші поля');
      case false:
        out.add('інших полів не приймає');
    }
    if (map['examples'] case final List<Object?> examples
        when examples.isNotEmpty) {
      out.add('приклад: ${_code(examples.first)}');
    }
  }

  /// Formats that only repeat the type of the field: the API's named types and
  /// the widths of the server's integers.
  static const _plainFormats = {
    'uuid',
    'date',
    'date-time',
    'int8',
    'int16',
    'int32',
    'int64',
    'uint',
    'uint8',
    'uint16',
    'uint32',
    'uint64',
    'float',
    'double',
  };

  /// `x-party {role, roleByOperation, side, settles, extra}` in words:
  /// «сторона документа: роль BUYER; бік CUSTOMER;
  /// сторона угоди — doc.list {counterparty}».
  static String _partyWords(JsonMap party) {
    final r = JsonReader(party);
    final byOperation = r.mapOr('roleByOperation');
    final parts = [
      if (r.optString('role') case final role?) 'роль $role',
      if (byOperation.isNotEmpty)
        'роль за операцією: '
            '${[for (final e in byOperation.entries) '${e.key} → ${e.value}'].join(', ')}',
      if (r.optString('side') case final side?) 'бік $side',
      if (r.boolOr('settles', false))
        'сторона угоди — doc.list {counterparty}'
      else if (r.boolOr('extra', false))
        'додаткова сторона',
    ];
    return parts.isEmpty
        ? 'сторона документа — doc.list {party}'
        : 'сторона документа (doc.list {party}): ${parts.join('; ')}';
  }

  static String _refWords(JsonMap ref) {
    final r = JsonReader(ref);
    if (r.optMap('subcontoOf') case final s?) {
      final of = JsonReader(s);
      return 'аналітика ${of.optInt('index') ?? ''} рахунку з поля '
          '«${of.stringOr('accountField', '')}»';
    }
    if (r.optString('typeFrom') case final field?) {
      return 'посилання, тип якого задає поле «$field»';
    }
    final type = r.optString('type');
    final types = r.stringList('types');
    final wire = r.optString('kind');
    return switch (parseWire(XRefKind.values, wire)) {
      XRefKind.catalog => 'посилання на довідник «${type ?? ''}»',
      XRefKind.document when types.isNotEmpty =>
        'посилання на документ: ${types.join(', ')}',
      XRefKind.document => 'посилання на документ',
      XRefKind.documentType => 'код типу документа',
      XRefKind.account => 'рахунок плану рахунків',
      null when wire != null => 'посилання: $wire',
      null => 'посилання',
    };
  }

  /// Where a reference leads in the model: the catalog, the only type of
  /// documents.
  static (String, String)? _linkOf(JsonMap map) {
    final ref = map['x-ref'];
    if (ref is! Map) return null;
    final r = JsonReader(asJsonMap(ref));
    final type = r.optString('type');
    final types = r.stringList('types');
    return switch (parseWire(XRefKind.values, r.optString('kind'))) {
      XRefKind.catalog when type != null => (
        'catalog:$type',
        'довідник «$type»',
      ),
      XRefKind.document when types.length == 1 => (
        'doc:${types.single}',
        'документ «${types.single}»',
      ),
      XRefKind.catalog ||
      XRefKind.document ||
      XRefKind.documentType ||
      XRefKind.account ||
      null => null,
    };
  }

  /// `x-required` of a field in words: the moment it is required at.
  /// The moments are the purposes of `api.schema` that make the field
  /// required ([ApiSchemaPurpose]: `api.schema {purpose}`).
  static String? _requiredFor(String? moment) =>
      switch (ApiSchemaPurpose.parse(moment)) {
        ApiSchemaPurpose.post => 'для проведення',
        ApiSchemaPurpose.item => 'для елемента',
        ApiSchemaPurpose.save || ApiSchemaPurpose.group || null => null,
      };

  /// `x-valuesFrom` in words: the method that lists the values and the field
  /// they depend on.
  static String _valuesFrom(JsonReader from) {
    final method = from.requireString('method');
    return switch (from.optString('dependsOn')) {
      final field? => 'значення — з $method, за полем «$field»',
      null => 'значення — з $method',
    };
  }

  static String _text(Object? value) =>
      value is String ? value : jsonEncode(value);

  static String _code(Object? value) => jsonEncode(value);
}

class _Flat {
  _Flat(this.schema);

  JsonMap schema;
  String? refName;
  String? typeHint;
  bool nullable = false;
  bool recursive = false;
  bool deferred = false;
  (String, String)? link;
  List<Object?> variants = const [];
  List<SchemaEnumValue> enumValues = const [];
}

/// [condition] in words: «поле «operation» — одне з: SALE, RETURN».
String conditionInWords(Condition condition) {
  String value(String v) => switch (v) {
    '' => 'порожнє',
    'true' => 'так',
    'false' => 'ні',
    _ => v,
  };
  String values(List<String> list) => list.map(value).join(', ');
  final field = condition.field;
  final any = condition.anyOf;
  final none = condition.notIn;
  if (field != null && any != null) {
    return any.length == 1
        ? 'поле «$field» — ${value(any.single)}'
        : 'поле «$field» — одне з: ${values(any)}';
  }
  if (field != null && none != null) {
    return none.length == 1
        ? 'поле «$field» — не ${value(none.single)}'
        : 'поле «$field» — жодне з: ${values(none)}';
  }
  String nested(Condition c) {
    final text = conditionInWords(c);
    return c.and.length + c.or.length > 1 ? '($text)' : text;
  }

  if (condition.and.isNotEmpty) return condition.and.map(nested).join(' і ');
  if (condition.or.isNotEmpty) return condition.or.map(nested).join(' або ');
  return 'умова без змісту';
}

/// The LIVR rules of a field (`x-livr`: a name, `{name: args}` or a list of
/// them) in words, in the order the server applies them. A rule this client
/// does not know is kept as written.
List<String> livrInWords(Object? rules) => [
  for (final rule in switch (rules) {
    null => const <Object?>[],
    final List<Object?> list => list,
    _ => [rules],
  })
    ..._livrRule(rule),
];

List<String> _livrRule(Object? rule) {
  if (rule is String) return [_livrWords(rule, null)];
  if (rule is Map) {
    return [
      for (final e in rule.entries) _livrWords(e.key.toString(), e.value),
    ];
  }
  return [jsonEncode(rule)];
}

String _livrWords(String name, Object? args) {
  String text(Object? v) => v is String ? v : jsonEncode(v);
  // A number argument and the noun agreed with it ([counted]).
  String ofNumber(Object? v, (String, String, String) forms) {
    final n = v is int ? v : int.tryParse(text(v));
    return n == null
        ? '${text(v)} ${forms.$3}'
        : counted(n, forms.$1, forms.$2, forms.$3);
  }

  List<Object?> list() => args is List<Object?> ? args : [args];
  String fields() => args is Map ? args.keys.join(', ') : text(args);
  return switch (name) {
    'required' => 'обов\'язкове',
    'not_empty' => 'не порожнє',
    'not_empty_list' => 'непорожній список',
    'any_object' || 'object' => 'об\'єкт',
    'string' => 'рядок',
    'integer' => 'ціле число',
    'positive_integer' => 'ціле число більше нуля',
    'decimal' => 'десяткове число',
    'positive_decimal' => 'десяткове число більше нуля',
    'boolean' => 'так або ні (true / false)',
    'uuid' => 'ідентифікатор (UUID)',
    'date' => 'дата РРРР-ММ-ДД',
    'iso_date' => 'дата РРРР-ММ-ДД',
    'iso_datetime' => 'дата й час ISO 8601',
    'period' => 'місяць РРРР-ММ',
    'amount' => 'сума: до 2 знаків після крапки',
    'qty' => 'кількість: до 3 знаків після крапки',
    'price' => 'ціна: до 4 знаків після крапки',
    'rate' => 'курс або ставка: до 4 знаків після крапки',
    'number' => 'десяткове число рядком',
    'account' => 'код рахунку: 2–6 цифр',
    'email' => 'адреса електронної пошти',
    'url' => 'адреса http(s)',
    'iban' => 'IBAN з контрольним числом',
    'digits' => 'лише цифри',
    'unique' => 'без повторів',
    'trim' => 'пробіли по краях відкидаються',
    'to_uc' => 'переводиться у верхній регістр',
    'to_lc' => 'переводиться в нижній регістр',
    'max_length' => 'не довше ${ofNumber(args, _charsOf)}',
    'min_length' => 'не коротше ${ofNumber(args, _charsOf)}',
    'length_equal' => 'рівно ${ofNumber(args, _chars)}',
    'length_between' =>
      'від ${text(list().first)} до ${ofNumber(list().last, _charsOf)}',
    'one_of' => 'одне з: ${list().map(text).join(', ')}',
    'not_one_of' => 'жодне з: ${list().map(text).join(', ')}',
    'eq' => 'дорівнює ${text(args)}',
    'default' => 'типово: ${jsonEncode(args)}',
    'like' => 'відповідає шаблону ${text(list().first)}',
    'min_number' => 'не менше ${text(args)}',
    'max_number' => 'не більше ${text(args)}',
    'number_between' => 'від ${text(list().first)} до ${text(list().last)}',
    'max_decimals' => 'не більше ${ofNumber(args, _signsOf)} після крапки',
    'nested_object' => 'об\'єкт з полями: ${fields()}',
    'list_of' => 'список; кожен елемент: ${livrInWords(args).join(', ')}',
    'list_of_objects' => 'список об\'єктів з полями: ${fields()}',
    'list_length' => 'довжина списку: ${list().map(text).join('–')}',
    'equal_to_field' => 'збігається з полем «${text(args)}»',
    'required_if' => 'обов\'язкове за умови ${jsonEncode(args)}',
    _ => args == null ? name : '$name: ${jsonEncode(args)}',
  };
}

/// «символ» after «рівно N», «символу» after «не довше N» (the genitive),
/// «знака» after «не більше N»: the forms for [counted].
const _chars = ('символ', 'символи', 'символів');
const _charsOf = ('символу', 'символів', 'символів');
const _signsOf = ('знака', 'знаків', 'знаків');
