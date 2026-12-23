import 'json.dart';
import 'models/meta.dart';

/// A reference found in the values taken from an initial body: [path] from the
/// root of the values (`[counterparty]`, `[goods, 0, item]`,
/// `[address, country]`), the [field] that describes it and the item [id].
/// [place] says where it is, in words for the user («поля «Номенклатура» у
/// рядку 1 табличної частини «Товари»»).
typedef RefSlot = ({
  List<Object> path,
  FieldMeta field,
  String id,
  String place,
});

/// The rule for the initial body of a new form (a document, a catalog item),
/// applied in one place to every value: **only what goes to the server as a
/// value is taken from the body; everything the form shows about a value (the
/// name of a referenced item, the `presentation` of a composite value, a text
/// under `<key>$`) comes from the server.**
///
/// The walk follows the description of each value in the metadata
/// ([FieldMeta.kind]) and at every level lets through only the keys the
/// description has:
///
/// * a scalar (`string`, `text`, the numbers (`int_`, `decimal`, `amount`,
///   `qty`, `price`, `rate`), `date`, `period`, `bool_`, `enum_`, `account`) is
///   one value (text, number, yes/no); the server checks its form;
/// * `ref` is the item id as text; its name is never taken (the server names
///   [refs], `nameRefs`);
/// * `composite` is an object of the parts of [FieldMeta.parts] (each part
///   walked by its own description, a reference part too), or one line of an
///   old value; `presentation` and every `<part>$` are dropped (the server
///   computes the presentation when it writes the value);
/// * a table part is a list of rows, each with the fields of the table part.
///
/// Every key with `$` is dropped silently (it is a text shown beside a value).
/// Anything else the description does not have (an unknown field, table part,
/// row field or part of a composite value, a value of the wrong shape) is not
/// taken and is named in [notAccepted] with a place the user understands. The
/// resulting form can be saved (the server's `UNKNOWN_FIELD` has nothing to
/// reject) or says what it did not take.
class PreparedValues {
  /// What was not taken, each line written for the user.
  final notAccepted = <String>[];

  /// The paths of the values taken (`counterparty`, `goods[0].item`): what the
  /// user would have typed.
  final changed = <String>[];

  /// The references taken, to be named by the server.
  final refs = <RefSlot>[];

  /// Takes the fields [fields] from [given], and the table parts [tables] from
  /// the same object (as in the `data` of a catalog item). [owner] says whose
  /// fields they are («у шапці документа виду «…»», «у довідника «…»»); [what]
  /// names [given] in the message about its shape.
  JsonMap takeFields(
    Object? given, {
    required List<FieldMeta> fields,
    List<TableMeta> tables = const [],
    required String owner,
    required String what,
  }) {
    final out = <String, Object?>{};
    if (given == null) return out;
    if (given is! Map) {
      notAccepted.add('$what не прийнято: очікується об\'єкт полів');
      return out;
    }
    final byName = {for (final f in fields) f.name: f};
    for (final MapEntry(:key, :value) in asJsonMap(given).entries) {
      if (key.contains(r'$')) continue;
      if (byName[key] case final f?) {
        if (_value(f, value, [key], 'поля «${f.label}»') case final v?) {
          out[key] = v.$1;
          changed.add(key);
        }
        continue;
      }
      if (tables.where((t) => t.name == key).firstOrNull case final t?) {
        if (takeRows(value, t, [key]) case final rows?) out[key] = rows;
        continue;
      }
      notAccepted.add('Поле «$key» не прийнято: $owner такого поля немає');
    }
    return out;
  }

  /// Takes the rows of the table part [table] at [path] from [given]; returns
  /// `null` if [given] is not a list (reported in [notAccepted]).
  List<JsonMap>? takeRows(Object? given, TableMeta table, List<Object> path) {
    if (given is! List) {
      notAccepted.add(
        'Табличну частину «${table.label}» не прийнято: її рядки мають бути '
        'списком',
      );
      return null;
    }
    final byName = {for (final f in table.fields) f.name: f};
    final rows = <JsonMap>[];
    for (final (i, row) in given.indexed) {
      final where = 'у рядку ${i + 1} табличної частини «${table.label}»';
      if (row is! Map) {
        notAccepted.add(
          'Рядок ${i + 1} табличної частини «${table.label}» не прийнято: він '
          'має бути об\'єктом',
        );
        continue;
      }
      final at = rows.length;
      final kept = <String, Object?>{};
      for (final MapEntry(:key, :value) in asJsonMap(row).entries) {
        if (key.contains(r'$')) continue;
        final f = byName[key];
        if (f == null) {
          notAccepted.add('Поле «$key» $where не прийнято: такого поля немає');
          continue;
        }
        final rowPath = [...path, at, key];
        if (_value(f, value, rowPath, 'поля «${f.label}» $where')
            case final v?) {
          kept[key] = v.$1;
          changed.add('${path.join('.')}[$at].$key');
        }
      }
      rows.add(kept);
    }
    return rows;
  }

  /// The value of [f] taken from [v], wrapped in a record so that `null` can be
  /// a value; returns `null` if it was not taken (reported in [notAccepted]).
  (Object?,)? _value(FieldMeta f, Object? v, List<Object> path, String place) {
    if (v == null) return (null,);
    switch (f.kind) {
      case FieldKind.composite:
        if (v is String) return (v,);
        if (v is! Map) {
          notAccepted.add(
            'Значення $place не прийнято: очікуються його частини або один '
            'рядок',
          );
          return null;
        }
        final parts = {for (final p in f.parts) p.name: p};
        final out = <String, Object?>{};
        for (final MapEntry(:key, :value) in asJsonMap(v).entries) {
          // What the server shows about the value: never from the body.
          if (key == 'presentation' || key.contains(r'$')) continue;
          final p = parts[key];
          if (p == null) {
            notAccepted.add(
              'Частину «$key» $place не прийнято: у цього поля такої частини '
              'немає',
            );
            continue;
          }
          if (_value(p, value, [...path, key], 'частини «${p.label}» $place')
              case final part?) {
            out[key] = part.$1;
          }
        }
        return (out,);
      // The block «Аналітика» (`{"<код виду>": "<id>"}`) and «Адреса витрат»
      // (`{"account", "analytics"}`): the server checks the types and the
      // values (livr `analytics`).
      case FieldKind.analytics || FieldKind.costAddress:
        if (v is Map) return (deepCopyJson(v),);
        notAccepted.add(
          'Значення $place не прийнято: очікуються значення видів аналітики',
        );
        return null;
      // The parts of «Розподілити рядок» (`{"share", "parts"}`): the server
      // checks the shares and the target of each part (livr `analytics_split`).
      case FieldKind.analyticsSplit:
        if (v is Map) return (deepCopyJson(v),);
        notAccepted.add(
          'Значення $place не прийнято: очікуються частини розподілу рядка',
        );
        return null;
      case FieldKind.ref:
        if (v is String) {
          if (v.isNotEmpty) {
            refs.add((path: path, field: f, id: v, place: place));
          }
          return (v,);
        }
        notAccepted.add(
          'Значення $place не прийнято: очікується посилання на елемент',
        );
        return null;
      case FieldKind.string ||
          FieldKind.text ||
          FieldKind.int_ ||
          FieldKind.decimal ||
          FieldKind.amount ||
          FieldKind.qty ||
          FieldKind.price ||
          FieldKind.rate ||
          FieldKind.date ||
          FieldKind.period ||
          FieldKind.bool_ ||
          FieldKind.enum_ ||
          FieldKind.account:
        if (v is String || v is num || v is bool) return (v,);
        notAccepted.add(
          'Значення $place не прийнято: очікується одне значення',
        );
        return null;
    }
  }
}

/// The object in [values] that [path] leads to without its last step (the
/// header, a row, a composite value), and the value's key in it; `null` if the
/// path no longer leads anywhere.
(JsonMap, String)? valueSlot(JsonMap values, List<Object> path) {
  Object? at = values;
  for (final step in path.sublist(0, path.length - 1)) {
    at = switch ((at, step)) {
      (final Map<Object?, Object?> m, final String k) => m[k],
      (final List<Object?> l, final int i) when i < l.length => l[i],
      _ => null,
    };
  }
  final key = path.last;
  if (at is! Map || key is! String) return null;
  return (asJsonMap(at), key);
}
