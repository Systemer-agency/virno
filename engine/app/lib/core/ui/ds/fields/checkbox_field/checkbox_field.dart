import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../overflow_text/overflow_text.dart';
import '../../tokens/ds_tokens.dart';
import '../field_style.dart';

/// A yes/no field among other fields: the same height as they are
/// ([DsSize.control]), with the label to the right of the box on one line.
///
/// [DsCheckboxField.inline] is the same choice among the buttons and texts of a
/// bar or over a table («Провести створені документи» of the statement import,
/// «Обране» of the reports): as wide as its label. A single `FilterChip` there
/// would look like a button; chips are for a choice of several values
/// (`page_style_test.dart`).
class DsCheckboxField extends StatelessWidget {
  const DsCheckboxField({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    this.errorText,
    this.helperText,
    this.autofocus = false,
    this.besideFields = false,
  }) : inline = false,
       tooltip = null;

  const DsCheckboxField.inline({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    this.tooltip,
    this.autofocus = false,
  }) : inline = true,
       errorText = null,
       helperText = null,
       besideFields = false;

  /// The field stands in a row of fields with names over them: it leaves the
  /// room of a name above its box, so the two line up.
  final bool besideFields;

  /// Among buttons and texts, as wide as the label; not a field of a form.
  final bool inline;

  /// What the choice does, on hover ([DsCheckboxField.inline]).
  final String? tooltip;

  final String label;
  final bool value;

  /// `null` makes the field read-only.
  final ValueChanged<bool>? onChanged;
  final String? errorText;

  /// Shown under the field, like the helper of the other fields (why the
  /// field is read-only: «Змінюється документом «Податковий статус»»).
  final String? helperText;
  final bool autofocus;

  /// Space toggles the box; Enter goes to the next field, as in every
  /// other field of a form.
  static const enterMovesOn = <ShortcutActivator, Intent>{
    SingleActivator(LogicalKeyboardKey.enter): NextFocusIntent(),
    SingleActivator(LogicalKeyboardKey.numpadEnter): NextFocusIntent(),
  };

  @override
  Widget build(BuildContext context) =>
      inline ? _inline(context) : _field(context);

  /// The box and its label on one line. A click anywhere on it or Space toggles
  /// it, and Enter moves on, as in a field. It is one node in the semantics
  /// tree: a check box with its name.
  Widget _inline(BuildContext context) {
    final theme = Theme.of(context);
    final toggle = onChanged;
    final style = DsFieldStyle.textOf(context);
    final box = MergeSemantics(
      child: MouseRegion(
        cursor: toggle == null
            ? SystemMouseCursors.basic
            : SystemMouseCursors.click,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          excludeFromSemantics: true,
          onTap: toggle == null ? null : () => toggle(!value),
          child: ConstrainedBox(
            constraints: BoxConstraints(
              minHeight:
                  theme.materialTapTargetSize == MaterialTapTargetSize.padded
                  ? DsSize.touchTarget
                  : DsSize.control,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Shortcuts(
                  shortcuts: enterMovesOn,
                  child: Checkbox(
                    value: value,
                    autofocus: autofocus,
                    visualDensity: const VisualDensity(
                      horizontal: VisualDensity.minimumDensity,
                      vertical: VisualDensity.minimumDensity,
                    ),
                    materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    onChanged: toggle == null
                        ? null
                        : (v) => toggle(v ?? false),
                  ),
                ),
                const SizedBox(width: DsSpace.xs),
                Flexible(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: toggle == null
                        ? style.copyWith(color: theme.disabledColor)
                        : style,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    final tip = tooltip;
    return tip == null
        ? box
        : Tooltip(message: tip, excludeFromSemantics: true, child: box);
  }

  Widget _field(BuildContext context) => InputDecorator(
    decoration: InputDecoration(
      errorText: errorText,
      helperText: helperText,
      border: InputBorder.none,
      filled: false,
      // In a row of fields the box stands beside their boxes, under the room of
      // their names.
      contentPadding: besideFields
          ? EdgeInsets.only(top: DsFieldStyle.labelRoom(context))
          : EdgeInsets.zero,
    ),
    child: SizedBox(
      height: DsSize.control,
      child: Shortcuts(
        shortcuts: enterMovesOn,
        child: CheckboxListTile(
          value: value,
          dense: true,
          // ListTile's dense one-line height (48) less 4 × 4 = 32.
          visualDensity: const VisualDensity(
            horizontal: VisualDensity.minimumDensity,
            vertical: VisualDensity.minimumDensity,
          ),
          contentPadding: EdgeInsets.zero,
          controlAffinity: ListTileControlAffinity.leading,
          autofocus: autofocus,
          // One line: the field is as high as the others, a longer label is
          // cut, not drawn over the field below it, and is whole on hover.
          title: OverflowText(label, style: DsFieldStyle.textOf(context)),
          onChanged: onChanged == null ? null : (v) => onChanged!(v ?? false),
        ),
      ),
    ),
  );
}
