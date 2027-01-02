import 'package:material_ui/material_ui.dart';

import 'ds_tokens.dart';

/// The shape of a theme: corner radii, the vertical rules of a grid, and how a
/// block stands out ([outlined]). The form of virno is white sheets with large
/// eased corners on the colour of the section (`docs/brand/`): a sheet, a field
/// and a quiet button are told by their fill, with no line around them. Only a
/// layer that floats over the page (a list under a field, a menu, the button of
/// «Помічник») has a soft shadow ([overlayShadow]).
///
/// A theme may change only what takes no room in the layout. Sizes, paddings and
/// line widths are the same in every theme ([DsSize], [DsSpace], [DsForm],
/// [DsLine]): this class has no fields for them.
///
/// The theme installs one instance (`DsThemeSpec.shape`). Components of `ds/`
/// and the shell read it through [DsShape.of]; the radii of buttons, fields,
/// chips, cards and dialogs go through `ThemeData`.
@immutable
class DsShape extends ThemeExtension<DsShape> {
  const DsShape({
    required this.radiusControl,
    required this.radiusCard,
    required this.radiusDialog,
    required this.radiusMark,
    required this.gridColumnRules,
    required this.outlined,
  });

  /// «virno», the default: the corners of the brand book, 26 px for a tile, 16 px
  /// for a field and a button, 8 px for a small mark; the rows of a grid are
  /// ruled, its columns are not; no line around a block.
  static const virno = DsShape(
    radiusControl: DsRadius.control,
    radiusCard: DsRadius.card,
    radiusDialog: DsRadius.dialog,
    radiusMark: DsRadius.mark,
    gridColumnRules: false,
    outlined: false,
  );

  /// The same corners with a line around every block, field and quiet button:
  /// «Біла» and «Контраст», where the page has no colour to tell them apart.
  static const lined = DsShape(
    radiusControl: DsRadius.control,
    radiusCard: DsRadius.card,
    radiusDialog: DsRadius.dialog,
    radiusMark: DsRadius.mark,
    gridColumnRules: false,
    outlined: true,
  );

  /// A field, a button, a chip, a banner, a list that opens under a field, an
  /// entry of the side panel.
  final double radiusControl;

  /// A tile: a card, a panel, a table.
  final double radiusCard;

  /// A dialog and a card of the cascade.
  final double radiusDialog;

  /// A small mark: a status label, a tooltip, a counter, the square of an icon.
  final double radiusMark;

  /// Painted vertical rules between the columns of a grid
  /// (`GridStyle.rowBackground`, `headerForeground`, `footerForeground`).
  final bool gridColumnRules;

  /// A tile, a field and a quiet button have a line around them; otherwise their
  /// fill alone tells them from what they lie on.
  final bool outlined;

  /// The form of the current theme; that of the default «virno» when a
  /// test builds a bare `ThemeData`.
  static DsShape of(BuildContext context) => ofTheme(Theme.of(context));

  /// The shape of [theme] (for code that has a `ThemeData` rather than a
  /// context).
  static DsShape ofTheme(ThemeData theme) =>
      theme.extension<DsShape>() ?? virno;

  /// The shape of a status label.
  ShapeBorder get markShape => RoundedRectangleBorder(
    borderRadius: BorderRadius.all(Radius.circular(radiusMark)),
  );

  /// The edge of a tile of a page, which takes no room.
  ShapeBorder tile(ColorScheme scheme) => RoundedRectangleBorder(
    borderRadius: BorderRadius.circular(radiusCard),
    side: tileSide(scheme),
  );

  /// The line around a tile: none when the fill tells it ([outlined]).
  BorderSide tileSide(ColorScheme scheme) =>
      outlined ? BorderSide(color: scheme.outlineVariant) : BorderSide.none;

  /// The outline of a layer over the page (a dialog, a card, a menu), which takes
  /// no room: a line of ink in an [outlined] theme, else a soft one that goes
  /// with [overlayShadow].
  BorderSide overlaySide(ColorScheme scheme) => BorderSide(
    color: outlined
        ? scheme.onSurface
        : scheme.onSurface.withValues(alpha: 0.08),
  );

  /// The shadow of a layer that floats over the page without a veil under it: a
  /// list under a field, a menu, the button of «Помічник».
  List<BoxShadow> overlayShadow(ColorScheme scheme) => outlined
      ? const []
      : [
          BoxShadow(
            color: scheme.scrim.withValues(alpha: 0.13),
            offset: const Offset(0, 8),
            blurRadius: 22,
          ),
        ];

  /// [overlayShadow] as the elevation of a Material and its colour.
  double get overlayElevation => outlined ? 0 : 6;
  Color overlayShadowColor(ColorScheme scheme) =>
      scheme.scrim.withValues(alpha: outlined ? 0 : 0.45);

  @override
  DsShape copyWith({
    double? radiusControl,
    double? radiusCard,
    double? radiusDialog,
    double? radiusMark,
    bool? gridColumnRules,
    bool? outlined,
  }) => DsShape(
    radiusControl: radiusControl ?? this.radiusControl,
    radiusCard: radiusCard ?? this.radiusCard,
    radiusDialog: radiusDialog ?? this.radiusDialog,
    radiusMark: radiusMark ?? this.radiusMark,
    gridColumnRules: gridColumnRules ?? this.gridColumnRules,
    outlined: outlined ?? this.outlined,
  );

  @override
  DsShape lerp(covariant DsShape? other, double t) {
    if (other == null) return this;
    return t < 0.5 ? this : other;
  }
}
