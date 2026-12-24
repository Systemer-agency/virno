import 'package:material_ui/material_ui.dart';

import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import 'field_border.dart';
import 'field_button/field_button.dart';

/// The look of form fields: the single source of truth.
///
/// Every field of the client (`TextField`, the metadata editors of
/// `FieldEditor`, reference and read-only displays, choices, search boxes) gets
/// its text style, paddings, height and in-field buttons from here, so the
/// fields of a form can never differ in height or font. A feature sets only the
/// semantic parts of a decoration: label, hint, helper, error, prefix or suffix
/// content (via [DsFieldButton]) and `filled` for read-only.
///
/// The numbers come from the tokens (`tokens/ds_tokens.dart`): field height =
/// [DsSize.control] = line box + 2 × vertical padding.
abstract final class DsFieldStyle {
  /// The text of a field, whether typed, read-only or the display text of a
  /// reference. The theme installs it as `textTheme.bodyLarge`, the style
  /// Material 3 uses for `TextField` input and inline hints.
  static const text = TextStyle(
    fontSize: DsFontSize.body,
    height: DsLineHeight.body / DsFontSize.body,
    fontWeight: FontWeight.w400,
    letterSpacing: 0,
    leadingDistribution: TextLeadingDistribution.even,
  );

  /// Machine text typed into a field (JSON, XML): monospace, same line box.
  static const codeText = TextStyle(
    fontFamily: DsFont.mono,
    fontSize: DsFontSize.caption,
    height: DsLineHeight.body / DsFontSize.caption,
    leadingDistribution: TextLeadingDistribution.even,
  );

  /// Height of a single-line field without helper or error text.
  static const double height = DsSize.control;

  /// Vertical padding that brings content of [inner] height to [height].
  static double _vertical(double inner) => (height - inner) / 2;

  /// Paddings of a text-like field (the line box is the content).
  static final EdgeInsets contentPadding = EdgeInsets.symmetric(
    horizontal: DsSpace.md,
    vertical: _vertical(DsLineHeight.body),
  );

  /// Box of a prefix or suffix icon: one field button plus a small gap.
  static const iconConstraints = BoxConstraints(
    minWidth: DsSize.fieldButton + DsSpace.xs,
    minHeight: DsSize.fieldButton,
  );

  /// The field text resolved against the theme (color, font family).
  static TextStyle textOf(BuildContext context) =>
      Theme.of(context).textTheme.bodyLarge ?? text;

  /// Helper text style: `null` (the theme's) for an explanation, the
  /// warning color when the helper warns.
  static TextStyle? helperOf(BuildContext context, {required bool warning}) =>
      warning
      ? TextStyle(
          fontSize: DsFontSize.caption,
          color: Theme.of(context).colorScheme.tertiary,
        )
      : null;

  /// Decoration of an inline grid cell editor (document tables): no border,
  /// no padding; the row ([DsSize.gridRow]) is the box. Same text as fields.
  static InputDecoration gridCellDecoration({String? hint}) =>
      InputDecoration.collapsed(hintText: hint);

  /// Decoration of one end of a period field (`DsPeriodRangeField`): no border,
  /// label or padding, because the frame of the period is the box and shows the
  /// label and the message. The text is the same as in fields.
  static InputDecoration periodEndDecoration({String? hint}) =>
      InputDecoration.collapsed(hintText: hint);

  /// [decoration] of an empty required field: its border (the role
  /// `fieldRequiredEmpty`) says «заповніть» before the user tries to save; a
  /// field with an error keeps [decoration] as is. Called only by the fields
  /// that know whether they are `required`: the metadata field editor, the
  /// period field and the composite field.
  static InputDecoration requiredEmpty(
    BuildContext context,
    InputDecoration decoration,
  ) {
    final color = DsColors.of(context).fieldRequiredEmpty;
    if (decoration.errorText != null) return decoration;
    final border = OutlineInputBorder(
      borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      borderSide: BorderSide(color: color, width: DsFieldLine.strong),
    );
    return decoration.copyWith(enabledBorder: border);
  }

  /// The number of lines the text under a field may take: as many as it needs.
  /// The helper and the error under a field are never cut: for a document
  /// created «на підставі», the date limit and its rejection message quote the
  /// whole title of the base document (a cut one ends like «…«Акт викона…»). A
  /// limit is set only because `TextOverflow.ellipsis` without one keeps a
  /// single line; no message comes near it. The form measures its rows
  /// (`FormUnit`), so a taller row only pushes the next one down.
  static const messageMaxLines = 1 << 10;

  /// The theme of every `InputDecorator` and `TextField` in the application.
  /// [colors] gives the fill of a read-only field and the colour of the hint
  /// text, [shape] the radius.
  static InputDecorationThemeData theme(
    ColorScheme scheme,
    DsColors colors,
    DsShape shape,
  ) {
    final labelBase = text.copyWith(height: 1);
    final radius = BorderRadius.circular(shape.radiusControl);
    OutlineInputBorder line(Color color, {double width = DsFieldLine.rest}) =>
        OutlineInputBorder(
          borderRadius: radius,
          borderSide: BorderSide(color: color, width: width),
        );
    DsFocusBorder focus(Color color) => DsFocusBorder(
      borderRadius: radius,
      borderSide: BorderSide(color: color, width: DsFieldLine.strong),
    );
    return InputDecorationThemeData(
      // A field to fill in is a clean sheet on the page; what cannot be changed
      // takes the grey of [DsFieldDecoration.readOnly].
      filled: true,
      fillColor: scheme.surface,
      isDense: true,
      // Density is already in the tokens: no further −8 px of «compact».
      visualDensity: VisualDensity.standard,
      // The outline of a field says its state and nothing else: under the mouse
      // it does not change (Material draws it black there), with the keyboard it
      // takes the ink of the focus and a soft ring. It is one border resolved by
      // the state, not the five of the theme: those would also frame a field
      // that asks for no border of its own (the ends of a period).
      border: WidgetStateInputBorder.resolveWith((states) {
        final error = states.contains(WidgetState.error);
        if (states.contains(WidgetState.disabled)) {
          return line(scheme.outlineVariant);
        }
        if (states.contains(WidgetState.focused)) {
          return focus(error ? scheme.error : colors.focusRing);
        }
        return line(error ? scheme.error : scheme.outline);
      }),
      contentPadding: contentPadding,
      floatingLabelBehavior: FloatingLabelBehavior.always,
      labelStyle: WidgetStateTextStyle.resolveWith(
        (states) => labelBase.copyWith(
          color: states.contains(WidgetState.disabled)
              ? scheme.onSurface.withValues(alpha: DsOpacity.disabled)
              : states.contains(WidgetState.error)
              ? scheme.error
              : states.contains(WidgetState.focused)
              ? colors.focusRing
              : scheme.onSurfaceVariant,
        ),
      ),
      hintStyle: text.copyWith(color: colors.fieldHint),
      hintMaxLines: 1,
      helperStyle: TextStyle(
        fontSize: DsFontSize.caption,
        color: scheme.onSurfaceVariant,
      ),
      errorStyle: TextStyle(fontSize: DsFontSize.caption, color: scheme.error),
      // Text under a narrow field (the field state, a check digit warning, an
      // error) wraps in full instead of being cut to «Контрольний розряд не
      // з…»: by default Flutter keeps one line with an ellipsis.
      helperMaxLines: messageMaxLines,
      errorMaxLines: messageMaxLines,
      prefixIconConstraints: iconConstraints,
      suffixIconConstraints: iconConstraints,
    );
  }
}

/// The look of a field that shows a value and does not take one.
extension DsFieldDecoration on InputDecoration {
  /// This decoration with the grey fill of a read-only field if [when]; a field
  /// to fill in keeps the clean fill of the theme.
  InputDecoration readOnly(BuildContext context, {bool when = true}) =>
      when ? copyWith(fillColor: DsColors.of(context).fieldReadOnlyFill) : this;
}
