import 'package:material_ui/material_ui.dart';

import 'ds_tokens.dart';

/// How the rule above the totals footer of a grid is drawn
/// ([DsShape.gridFooterRule]).
enum GridFooterRule {
  /// One thin line of `outline` («virno»).
  single,

  /// A thick line of `primary` (a banking ledger).
  thick,

  /// A double line of `primary` under the figures, as in a ledger book.
  doubled,
}

/// The shape of a theme: corner radii, shadows, the look of grids, the weight
/// of headings and the way a status is shown. A theme may change only what
/// takes no room in the layout: a radius, a shadow, a painted line, a thinner
/// heading. Sizes, paddings and border widths are the same in every theme
/// ([DsSize], [DsSpace], [DsForm]): this class has no fields for them, so a
/// theme cannot change them.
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
    required this.radiusNavItem,
    required this.pillRadius,
    required this.elevationSurface,
    required this.elevationMenu,
    required this.elevationCard,
    required this.elevationDialog,
    required this.flatOverlays,
    required this.gridStripes,
    required this.gridColumnRules,
    required this.gridRowRules,
    required this.gridFooterRule,
    required this.gridSelectionBar,
    required this.headingWeight,
    required this.statusPills,
    this.buttonSheen = 0,
  });

  /// «virno», the default: big rounded corners, full pills, hairlines with soft
  /// deep shadows (`ColorScheme.shadow` is see-through, so a shadow never looks
  /// like a dark edge); striped grids without rules.
  static const virno = DsShape(
    radiusControl: DsRadius.control,
    radiusCard: DsRadius.card,
    radiusDialog: DsRadius.dialog,
    radiusNavItem: DsRadius.navItem,
    // A status pill is a full pill.
    pillRadius: null,
    elevationSurface: 1.5,
    elevationMenu: 10,
    elevationCard: 14,
    elevationDialog: 18,
    flatOverlays: true,
    gridStripes: true,
    gridColumnRules: false,
    gridRowRules: false,
    gridFooterRule: GridFooterRule.single,
    gridSelectionBar: true,
    headingWeight: DsFontWeight.strong,
    statusPills: true,
    buttonSheen: 0.10,
  );

  /// A field, a button, a chip, a banner, a list that opens under a field.
  final double radiusControl;

  /// A card, a panel, a list of suggestions, a tile.
  final double radiusCard;

  /// A dialog and a card of the cascade.
  final double radiusDialog;

  /// Corner radius of a side menu entry.
  final double radiusNavItem;

  /// Corner radius of a status pill; `null` means fully rounded (a stadium).
  final double? pillRadius;

  /// Shadow of a card lying on the page: a hint of depth beside
  /// its hairline border; 0 in a theme without shadows.
  final double elevationSurface;

  /// Shadow of a list over the page: the options of a choice field, the
  /// suggestions of a reference field.
  final double elevationMenu;

  /// Shadow of a card of the cascade (`AppCard`).
  final double elevationCard;

  /// Shadow of a dialog.
  final double elevationDialog;

  /// Whether overlays (dialogs, cards, lists) are outlined with a hairline of
  /// `outlineVariant`, with or without a shadow; the shape of the overlay
  /// paints the line, which takes no room.
  final bool flatOverlays;

  /// Odd rows of a grid have the stripe colour (`DsColors.gridStripe`).
  final bool gridStripes;

  /// Painted vertical rules between the columns of a grid
  /// (`GridStyle.rowBackground`, `headerForeground`, `footerForeground`).
  final bool gridColumnRules;

  /// Whether a line is painted under every row of a grid
  /// (`GridStyle.rowBackground`).
  final bool gridRowRules;

  /// The rule above the totals footer of a grid
  /// (`GridStyle.footerForeground`).
  final GridFooterRule gridFooterRule;

  /// The selected row of a focused grid is marked by a painted bar of
  /// `DsColors.focusRing` along its left edge (`GridStyle.rowForeground`).
  final bool gridSelectionBar;

  /// Weight of page and dialog titles: [DsFontWeight.strong] or thinner, never
  /// heavier. Thinner text is narrower, so a title never overflows its line.
  final FontWeight headingWeight;

  /// Whether a status in a title bar is a pill (tone container) rather than a
  /// coloured label. The pill has padding that the label lacks, so turning it
  /// off moves the title bar: the layout test
  /// (`engine/app/test/core/theme/theme_layout_test.dart`) keeps it on in every
  /// theme.
  final bool statusPills;

  /// Corner radius of a tooltip: a small label, so its corners are never
  /// rounder than [radiusMark].
  double get radiusTooltip =>
      radiusControl < radiusMark ? radiusControl : radiusMark;

  /// The largest radius of a small mark: a tooltip, a key cap, the square of an
  /// icon.
  static const double radiusMark = 8;

  /// How much lighter the top of a filled button is than its bottom, 0…1: the
  /// button is a gradient of its own colour; 0 means a flat button.
  final double buttonSheen;

  /// The form of the current theme; that of the default «virno» when a
  /// test builds a bare `ThemeData`.
  static DsShape of(BuildContext context) => ofTheme(Theme.of(context));

  /// The shape of [theme] (for code that has a `ThemeData` rather than a
  /// context).
  static DsShape ofTheme(ThemeData theme) =>
      theme.extension<DsShape>() ?? virno;

  /// The shape of a status pill.
  ShapeBorder get pillShape => switch (pillRadius) {
    null => const StadiumBorder(),
    final r => RoundedRectangleBorder(
      borderRadius: BorderRadius.all(Radius.circular(r)),
    ),
  };

  /// The outline of an overlay in a flat theme ([flatOverlays]), none
  /// otherwise.
  BorderSide overlaySide(ColorScheme scheme) =>
      flatOverlays ? BorderSide(color: scheme.outlineVariant) : BorderSide.none;

  @override
  DsShape copyWith({
    double? radiusControl,
    double? radiusCard,
    double? radiusDialog,
    double? radiusNavItem,
    double? elevationSurface,
    double? elevationMenu,
    double? elevationCard,
    double? elevationDialog,
    bool? flatOverlays,
    bool? gridStripes,
    bool? gridColumnRules,
    bool? gridRowRules,
    GridFooterRule? gridFooterRule,
    bool? gridSelectionBar,
    FontWeight? headingWeight,
    bool? statusPills,
    double? buttonSheen,
  }) => DsShape(
    radiusControl: radiusControl ?? this.radiusControl,
    radiusCard: radiusCard ?? this.radiusCard,
    radiusDialog: radiusDialog ?? this.radiusDialog,
    radiusNavItem: radiusNavItem ?? this.radiusNavItem,
    pillRadius: pillRadius,
    elevationSurface: elevationSurface ?? this.elevationSurface,
    elevationMenu: elevationMenu ?? this.elevationMenu,
    elevationCard: elevationCard ?? this.elevationCard,
    elevationDialog: elevationDialog ?? this.elevationDialog,
    flatOverlays: flatOverlays ?? this.flatOverlays,
    gridStripes: gridStripes ?? this.gridStripes,
    gridColumnRules: gridColumnRules ?? this.gridColumnRules,
    gridRowRules: gridRowRules ?? this.gridRowRules,
    gridFooterRule: gridFooterRule ?? this.gridFooterRule,
    gridSelectionBar: gridSelectionBar ?? this.gridSelectionBar,
    headingWeight: headingWeight ?? this.headingWeight,
    statusPills: statusPills ?? this.statusPills,
    buttonSheen: buttonSheen ?? this.buttonSheen,
  );

  @override
  DsShape lerp(covariant DsShape? other, double t) {
    if (other == null) return this;
    return t < 0.5 ? this : other;
  }
}
