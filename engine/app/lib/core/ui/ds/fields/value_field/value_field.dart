import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_shape.dart';
import '../field_style.dart';
import '../field_button/field_button.dart';
import '../field_text/field_text.dart';

/// A field that shows a value it does not let the user type: a choice made
/// elsewhere (a picker behind [actions] or [onTap]) or a read-only value.
class DsValueField extends StatelessWidget {
  const DsValueField({
    super.key,
    required this.label,
    required this.text,
    this.hint,
    this.errorText,
    this.readOnly = false,
    this.actions = const [],
    this.onTap,
    this.textAlign,
  });

  final String label;
  final String text;
  final String? hint;
  final String? errorText;

  /// Shown filled, like every read-only field.
  final bool readOnly;

  /// [DsFieldButton]s at the end of the field.
  final List<Widget> actions;

  /// Click and Enter / Space on the focused field.
  final VoidCallback? onTap;
  final TextAlign? textAlign;

  @override
  Widget build(BuildContext context) {
    final field = InputDecorator(
      isEmpty: text.isEmpty,
      decoration: DsFieldStyle.labelled(
        context,
        label,
        InputDecoration(
          hintText: hint,
          errorText: errorText,
          suffixIcon: actions.isEmpty
              ? null
              : DsFieldActions(children: actions),
        ),
      ).readOnly(context, when: readOnly),
      child: DsFieldText(text, textAlign: textAlign),
    );
    if (onTap == null) return field;
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      child: field,
    );
  }
}
