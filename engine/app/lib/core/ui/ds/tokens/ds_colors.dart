import 'package:material_ui/material_ui.dart';

import '../themes/virno.dart';

/// Colour roles of the design system that the Material 3 [ColorScheme] lacks:
/// the page, the side panel, the check mark, the debit and credit sides, the
/// rows of a grid, the states of a field, the focus, the veil of a covered
/// dialog, the tooltip, the series of a chart and the AI mark («Теми й кольорові
/// ролі»).
///
/// Each theme provides one instance (`DsThemeSpec.colors`). Every role is
/// required, so a theme that lacks one does not compile. Screens read the roles
/// through [DsColors.of] and components of `ds/`; they never define colours
/// themselves.
@immutable
class DsColors extends ThemeExtension<DsColors> {
  const DsColors({
    required this.page,
    required this.navBackground,
    required this.navForeground,
    required this.navMuted,
    required this.navSelectedForeground,
    required this.navSelectedBackground,
    required this.navField,
    required this.navBrand,
    required this.navCheck,
    required this.navIconLight,
    required this.navDivider,
    required this.topBarBackground,
    required this.check,
    required this.iconLight,
    required this.brandGround,
    required this.onBrandGround,
    required this.brandGroundCheck,
    required this.debit,
    required this.credit,
    required this.grandTotal,
    required this.deletedRowText,
    required this.gridHeaderText,
    required this.fieldReadOnlyFill,
    required this.fieldRequiredEmpty,
    required this.fieldHint,
    required this.focusRing,
    required this.rowSelection,
    required this.coveredVeil,
    required this.overlay,
    required this.tooltip,
    required this.onTooltip,
    required this.chartSeries,
    required this.aiMark,
    required this.onAiMark,
  });

  /// The roles of the default «virno» (`VirnoTheme.colors`).
  static const virno = VirnoTheme.colors;

  /// Background of a page (the scaffold), under the white sheets.
  final Color page;

  /// Background of the side panel.
  final Color navBackground;

  /// Text and icons of an entry of the panel.
  final Color navForeground;

  /// What steps back in the panel: a caption, a section the organization does not
  /// use («Показати всі розділи»).
  final Color navMuted;

  /// Text and icon of the selected entry.
  final Color navSelectedForeground;

  /// Fill of the selected entry: the paper of the page, so the entry and the page
  /// it opened are one sheet.
  final Color navSelectedBackground;

  /// Fill of a control of the panel (the organization, the period, the search).
  final Color navField;

  /// The letters of the logo on the panel.
  final Color navBrand;

  /// The check mark of the logo on the panel.
  final Color navCheck;

  /// The check mark of the logo on the tab of the open section: on a light tab
  /// the one of a sheet, on a dark tab the one of the panel.
  Color get navSelectedCheck =>
      ThemeData.estimateBrightnessForColor(navSelectedBackground) ==
          Brightness.light
      ? check
      : navCheck;

  /// The light of an icon of the panel (`DuoIcon`), under its line.
  final Color navIconLight;

  /// The light of the icon of the open section: on a light tab the one of a sheet,
  /// on a dark tab the one of the panel.
  Color get navSelectedIconLight =>
      ThemeData.estimateBrightnessForColor(navSelectedBackground) ==
          Brightness.light
      ? iconLight
      : navIconLight;

  /// Lines of the panel.
  final Color navDivider;

  /// Background of the bar of a phone and of the frame of the browser window.
  final Color topBarBackground;

  /// The check mark «звірено» on a sheet, and nothing else: no button, link or
  /// heading takes this colour (the main rule of the brand book).
  final Color check;

  /// The light of an icon on a sheet or a page (`DuoIcon`), under its line of ink.
  /// Decoration: what the icon shows is in its line.
  final Color iconLight;

  /// The green band of the identity, at most one on a screen: the side of the
  /// login.
  final Color brandGround;

  /// Text on [brandGround].
  final Color onBrandGround;

  /// The large check mark on [brandGround].
  final Color brandGroundCheck;

  /// Debit side (Дт) of entries.
  final Color debit;

  /// Credit side (Кт) of entries.
  final Color credit;

  /// The grand total of a document («Всього») among its totals.
  final Color grandTotal;

  /// Text of a row marked for deletion (struck through by
  /// `GridStyle.deletedRowText`).
  final Color deletedRowText;

  /// Text of the header row of a grid.
  final Color gridHeaderText;

  /// Fill of a read-only field.
  final Color fieldReadOnlyFill;

  /// Border of an empty required field.
  final Color fieldRequiredEmpty;

  /// Text of a hint (placeholder) inside a field.
  final Color fieldHint;

  /// The focus: the outline of a field and of a button with the keyboard, the frame
  /// of the current cell of a grid and the bar of the selected row.
  final Color focusRing;

  /// The fill of the selected row of a grid: a grey of the sheet, so that the
  /// bar at its edge and not a colour says which row it is («Контраст» keeps its
  /// yellow).
  final Color rowSelection;

  /// Veil over a dialog that has another dialog above it.
  final Color coveredVeil;

  /// Fill of everything that lies over the page: a dialog, a card of the
  /// cascade, a menu, the list that opens under a field (`RefSuggestList`).
  final Color overlay;

  /// Background of a tooltip.
  final Color tooltip;

  /// Text of a tooltip.
  final Color onTooltip;

  /// Colours of the series of a chart, in order.
  final List<Color> chartSeries;

  /// The AI mark: the fill of the button that calls an assistant and of the
  /// mark in the header of its panel ([aiMark]), and the icon on it
  /// ([onAiMark]).
  final Color aiMark;
  final Color onAiMark;

  /// The roles of the current theme; those of the default «virno» when
  /// a test builds a bare `ThemeData`.
  static DsColors of(BuildContext context) =>
      Theme.of(context).extension<DsColors>() ?? virno;

  /// A copy with the given roles replaced.
  @override
  DsColors copyWith({
    Color? page,
    Color? navBackground,
    Color? navForeground,
    Color? navMuted,
    Color? navSelectedForeground,
    Color? navSelectedBackground,
    Color? navField,
    Color? navBrand,
    Color? navCheck,
    Color? navIconLight,
    Color? navDivider,
    Color? topBarBackground,
    Color? check,
    Color? iconLight,
    Color? brandGround,
    Color? onBrandGround,
    Color? brandGroundCheck,
    Color? debit,
    Color? credit,
    Color? grandTotal,
    Color? deletedRowText,
    Color? gridHeaderText,
    Color? fieldReadOnlyFill,
    Color? fieldRequiredEmpty,
    Color? fieldHint,
    Color? focusRing,
    Color? rowSelection,
    Color? coveredVeil,
    Color? overlay,
    Color? tooltip,
    Color? onTooltip,
    List<Color>? chartSeries,
    Color? aiMark,
    Color? onAiMark,
  }) => DsColors(
    page: page ?? this.page,
    navBackground: navBackground ?? this.navBackground,
    navForeground: navForeground ?? this.navForeground,
    navMuted: navMuted ?? this.navMuted,
    navSelectedForeground: navSelectedForeground ?? this.navSelectedForeground,
    navSelectedBackground: navSelectedBackground ?? this.navSelectedBackground,
    navField: navField ?? this.navField,
    navBrand: navBrand ?? this.navBrand,
    navCheck: navCheck ?? this.navCheck,
    navIconLight: navIconLight ?? this.navIconLight,
    navDivider: navDivider ?? this.navDivider,
    topBarBackground: topBarBackground ?? this.topBarBackground,
    check: check ?? this.check,
    iconLight: iconLight ?? this.iconLight,
    brandGround: brandGround ?? this.brandGround,
    onBrandGround: onBrandGround ?? this.onBrandGround,
    brandGroundCheck: brandGroundCheck ?? this.brandGroundCheck,
    debit: debit ?? this.debit,
    credit: credit ?? this.credit,
    grandTotal: grandTotal ?? this.grandTotal,
    deletedRowText: deletedRowText ?? this.deletedRowText,
    gridHeaderText: gridHeaderText ?? this.gridHeaderText,
    fieldReadOnlyFill: fieldReadOnlyFill ?? this.fieldReadOnlyFill,
    fieldRequiredEmpty: fieldRequiredEmpty ?? this.fieldRequiredEmpty,
    fieldHint: fieldHint ?? this.fieldHint,
    focusRing: focusRing ?? this.focusRing,
    rowSelection: rowSelection ?? this.rowSelection,
    coveredVeil: coveredVeil ?? this.coveredVeil,
    overlay: overlay ?? this.overlay,
    tooltip: tooltip ?? this.tooltip,
    onTooltip: onTooltip ?? this.onTooltip,
    chartSeries: chartSeries ?? this.chartSeries,
    aiMark: aiMark ?? this.aiMark,
    onAiMark: onAiMark ?? this.onAiMark,
  );

  @override
  DsColors lerp(covariant DsColors? other, double t) {
    if (other == null) return this;
    return t < 0.5 ? this : other;
  }
}
