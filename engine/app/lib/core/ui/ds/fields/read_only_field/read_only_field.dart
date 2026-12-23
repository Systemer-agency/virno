import 'package:material_ui/material_ui.dart';

import '../value_field/value_field.dart';

/// A read-only display field (document number, computed totals): looks like
/// the read-only fields of `FieldEditor` next to it.
class DsReadOnlyField extends StatelessWidget {
  const DsReadOnlyField({
    super.key,
    required this.label,
    required this.text,
    this.textAlign,
  });

  final String label;
  final String text;
  final TextAlign? textAlign;

  @override
  Widget build(BuildContext context) => DsValueField(
    label: label,
    text: text,
    readOnly: true,
    textAlign: textAlign,
  );
}
