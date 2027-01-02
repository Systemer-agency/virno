import '../format/formatters.dart';
import '../json.dart';
import '../models/composite_value.dart';
import '../models/meta.dart';

/// The display text of a field value stored in [data] (header, row, catalog
/// data), according to its [FieldMeta]: references show `<name>$`, enums show
/// their label, and numbers and dates use the uk_UA format ([FieldMeta.plain]
/// numbers, such as a year or a code, have no thousands separators).
String displayFieldValue(FieldMeta meta, JsonMap data) {
  final value = data[meta.name];
  switch (meta.kind) {
    case FieldKind.ref:
      final repr = data[meta.reprKey];
      if (repr != null && repr.toString().isNotEmpty) return repr.toString();
      return value?.toString() ?? '';
    case FieldKind.account:
      return value?.toString() ?? '';
    case FieldKind.enum_:
      return meta.enumLabel(value) ?? '';
    case FieldKind.bool_:
      return value == null ? '' : Fmt.boolLabel(value);
    case FieldKind.composite:
      return compositeText(meta, value);
    // Shows the value names (and a cost address's account) that the server
    // wrote under `<field>$`; a split row shows «розподілено: 3 частини».
    case FieldKind.analytics ||
        FieldKind.costAddress ||
        FieldKind.analyticsSplit:
      final repr = data[meta.reprKey];
      return repr is String ? repr : '';
    case FieldKind.string ||
        FieldKind.text ||
        FieldKind.int_ ||
        FieldKind.decimal ||
        FieldKind.amount ||
        FieldKind.qty ||
        FieldKind.price ||
        FieldKind.rate ||
        FieldKind.date ||
        FieldKind.period:
      return Fmt.byKind(meta.kind, value, plain: meta.plain);
  }
}

/// [displayFieldValue] in the read view of a document: a quantity without the
/// zeros that say nothing ([Fmt.qtyRead]).
String displayReadValue(FieldMeta meta, JsonMap data) =>
    meta.kind == FieldKind.qty && !meta.plain
    ? Fmt.qtyRead(data[meta.name])
    : displayFieldValue(meta, data);

/// The display text of a [FieldKind.composite] field value: what the server
/// wrote it as (`presentation`); for an old one-line value (a string, or the
/// object's `text`), that line; for parts not written yet, their display texts
/// in [FieldMeta.parts] order, joined with «, ».
String compositeText(FieldMeta meta, Object? value) {
  final v = CompositeValue.of(value);
  if (v.text case final text?) return text;
  if (v.presentation case final shown?) return shown;
  if (v.oldTextFor(meta.parts) case final old?) return old;
  return [
    for (final p in meta.parts)
      if (displayFieldValue(p, v.parts).trim() case final t when t.isNotEmpty)
        t,
  ].join(', ');
}
