import 'package:material_ui/material_ui.dart';

import 'ds_tokens.dart';

/// The shape of a theme: corner radii and the vertical rules of a grid. The
/// form of virno is tiles on a sheet (`docs/brand/`): every block is a tile with
/// eased corners and its title inside. There is no shadow, gradient or stripe in
/// any theme; a layer over the page is told by its ink outline ([overlaySide]).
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
  });

  /// «virno», the default: the corners of the brand book, 16 px for a tile, 10 px
  /// for a field and a button, 6 px for a small mark; the rows of a grid are
  /// ruled, its columns are not.
  static const virno = DsShape(
    radiusControl: DsRadius.control,
    radiusCard: DsRadius.card,
    radiusDialog: DsRadius.dialog,
    radiusMark: DsRadius.mark,
    gridColumnRules: false,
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

  /// The edge of a tile of a page: eased corners and an even line, which takes no
  /// room.
  ShapeBorder tile(ColorScheme scheme) => RoundedRectangleBorder(
    borderRadius: BorderRadius.circular(radiusCard),
    side: BorderSide(color: scheme.outlineVariant),
  );

  /// The outline of a layer over the page (a dialog, a card, a menu): a line of
  /// ink, which takes no room. It stands in for the shadow other programs put
  /// under a layer.
  BorderSide overlaySide(ColorScheme scheme) =>
      BorderSide(color: scheme.onSurface);

  @override
  DsShape copyWith({
    double? radiusControl,
    double? radiusCard,
    double? radiusDialog,
    double? radiusMark,
    bool? gridColumnRules,
  }) => DsShape(
    radiusControl: radiusControl ?? this.radiusControl,
    radiusCard: radiusCard ?? this.radiusCard,
    radiusDialog: radiusDialog ?? this.radiusDialog,
    radiusMark: radiusMark ?? this.radiusMark,
    gridColumnRules: gridColumnRules ?? this.gridColumnRules,
  );

  @override
  DsShape lerp(covariant DsShape? other, double t) {
    if (other == null) return this;
    return t < 0.5 ? this : other;
  }
}
