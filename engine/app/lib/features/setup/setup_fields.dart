// The draft fields of the «Нове підприємство» wizard as the core form draws
// them: a field's name is its path in the draft (`requisites.code`). The core
// steps and the module parts (setup_slots.dart) describe their fields with
// them.
import '../../core/models/meta.dart';

/// A text field of the draft [path].
FieldMeta setupTextField(
  String path,
  String label, {
  bool required = false,
  String? hint,
  FieldSemantic? semantic,
  String? facet,
  String? pattern,
}) => FieldMeta(
  name: path,
  label: label,
  kind: FieldKind.string,
  required: required,
  hint: hint,
  semantic: semantic,
  facet: facet,
  // As the field of the organization (a code of digits: only digits are typed,
  // `DigitCode`).
  constraints: FieldConstraints(pattern: pattern),
);

/// A yes/no field at draft path [path]; [hint] explains in the tooltip what the
/// box means (no text under a field except the error).
FieldMeta setupFlagField(String path, String label, {String? hint}) =>
    FieldMeta(name: path, label: label, kind: FieldKind.bool_, hint: hint);

/// A date at draft path [path] (`YYYY-MM-DD`).
FieldMeta setupDateField(String path, String label, {bool required = false}) =>
    FieldMeta(
      name: path,
      label: label,
      kind: FieldKind.date,
      required: required,
    );

/// A list at draft path [path]: the values offered now, one of which is always
/// chosen.
FieldMeta setupListField(
  String path,
  String label,
  List<(String, String)> options,
) => FieldMeta(
  name: path,
  label: label,
  kind: FieldKind.enum_,
  required: true,
  enumValues: [for (final (v, l) in options) EnumValue(value: v, label: l)],
);
