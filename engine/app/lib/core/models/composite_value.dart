import '../json.dart';
import 'meta.dart';

/// The value of a [FieldKind.composite] field (an address, a full name) in the
/// wire form:
///
/// * an object of the parts (`{"postalCode": "01001", "street": "…"}`), a
///   reference part with its representation under `<part>$`, and the read-only
///   `presentation` the server computes when it writes the value (the `Display`
///   of the type);
/// * one line of text: a value written before the field had parts. It is shown
///   and printed as is until the accountant fills in the parts;
/// * nothing: `null`, `""` or an object with no part filled.
///
/// The client never builds or sends a `presentation`: the server's is shown
/// while the parts are the ones it was built from.
class CompositeValue {
  const CompositeValue._({this.parts = const {}, this.presentation, this.text});

  /// Reads a wire value; anything else than an object or a text is no
  /// value.
  factory CompositeValue.of(Object? wire) {
    if (wire is Map) {
      final shown = wire[presentationKey];
      return CompositeValue._(
        parts: {
          for (final MapEntry(:key, :value) in wire.entries)
            if (key != presentationKey) '$key': value,
        },
        presentation: shown is String && shown.trim().isNotEmpty ? shown : null,
      );
    }
    if (wire is String && wire.trim().isNotEmpty) {
      return CompositeValue._(text: wire);
    }
    return const CompositeValue._();
  }

  /// The key of the read-only text the server computes for the value.
  static const presentationKey = 'presentation';

  /// The parts by name in the wire form of a form (a reference part keeps
  /// its representation under `<part>$`), without [presentationKey].
  final JsonMap parts;

  /// What the server wrote the value as; `null` for a value it has not
  /// written yet (the parts were just changed) and for an old line of text.
  final String? presentation;

  /// An old value of one line of text, not divided into parts.
  final String? text;

  /// The value is an old line of text ([text]).
  bool get isText => text != null;

  /// The key of the old line of text kept inside the object of the parts
  /// (`Address.text`): a server may send an old value as
  /// `{"text": "…", "presentation": "…"}`.
  static const textKey = 'text';

  /// The legacy line of text of a value with none of its [fields] filled:
  /// [text], or `text` of the object if the parts do not declare it. `null` if
  /// the value has parts or no old line.
  String? oldTextFor(List<FieldMeta> fields) {
    if (text case final t?) return t;
    if (hasPartsOf(fields) || fields.any((f) => f.name == textKey)) {
      return null;
    }
    return switch (parts[textKey]) {
      final String t when t.trim().isNotEmpty => t,
      _ => null,
    };
  }

  /// Whether any of [fields] has a value in [parts].
  bool hasPartsOf(List<FieldMeta> fields) =>
      fields.any((f) => !isBlank(parts[f.name]));

  /// No text, no presentation and no part of [fields] filled.
  bool isEmptyFor(List<FieldMeta> fields) =>
      presentation == null && !hasPartsOf(fields) && oldTextFor(fields) == null;

  /// Builds the wire value of a composite field with the parts [fields] from
  /// the [values] of its dialog: the filled parts, a reference with its
  /// `<part>$`; `null` if no part is filled. It has no `presentation`: the
  /// server computes it when it writes the value.
  static JsonMap? wireOf(List<FieldMeta> fields, Map<String, Object?> values) {
    final out = <String, Object?>{};
    for (final f in fields) {
      final v = values[f.name];
      if (isBlank(v)) continue;
      out[f.name] = v;
      if (values[f.reprKey] case final repr?) out[f.reprKey] = repr;
    }
    return out.isEmpty ? null : out;
  }

  /// An empty part: none, or a text of spaces only.
  static bool isBlank(Object? v) =>
      v == null || (v is String && v.trim() == '');
}
