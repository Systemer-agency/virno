import 'package:material_ui/material_ui.dart';

import '../../../models/sections.dart';
import '../themes/virno.dart';

/// Colour roles of the design system that the Material 3 [ColorScheme] lacks:
/// the page, the navigation panel, the accents of the accounting areas, the
/// debit and credit sides, the rows of a grid, the states of a field, the
/// focus, the veil of a covered dialog, the tooltip, the series of a chart and
/// the AI mark («Теми й кольорові ролі»).
///
/// Each theme provides one instance (`DsThemeSpec.colors`). Every role is
/// required, so a theme that lacks one does not compile; only the colours of the
/// logo beyond [navBrand] may be left out ([navBrandTick], [surfaceBrand],
/// [surfaceBrandTick]): the logo is then of one colour. Screens read the roles
/// through [DsColors.of] and components of `ds/`; they never define colours
/// themselves.
@immutable
class DsColors extends ThemeExtension<DsColors> {
  const DsColors({
    required this.page,
    required this.navBackground,
    this.navBackgroundEnd,
    this.navGlow,
    required this.navForeground,
    required this.navMuted,
    required this.navSelectedForeground,
    required this.navSelectedBackground,
    required this.navSelectedTint,
    required this.navSelectedBar,
    required this.navBrand,
    this.navBrandTick,
    this.surfaceBrand,
    this.surfaceBrandTick,
    required this.navDivider,
    required this.topBarBackground,
    required this.accents,
    required this.pageAccents,
    required this.pageAccent,
    required this.debit,
    required this.credit,
    required this.grandTotal,
    required this.deletedRowText,
    required this.gridHeaderText,
    required this.gridStripe,
    required this.fieldReadOnlyFill,
    required this.fieldRequiredEmpty,
    required this.fieldHint,
    required this.focusRing,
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

  /// Background of a page (the scaffold), under the white cards and the title
  /// bar.
  final Color page;

  /// Background of the navigation panel (its top, when [navBackgroundEnd] makes
  /// it a gradient).
  final Color navBackground;

  /// The colour the panel comes to at its bottom; `null` means a flat panel.
  /// The text of the panel is legible on both ends.
  final Color? navBackgroundEnd;

  /// A soft light of the identity in the corner of the panel, already
  /// see-through; `null` means none.
  final Color? navGlow;

  /// Text and icons of an entry of the panel.
  final Color navForeground;

  /// A section the organization does not use («Показати всі розділи»).
  final Color navMuted;

  /// Text of the selected entry.
  final Color navSelectedForeground;

  /// Fill of the selected entry; `null` means a tint of the accent of its
  /// section ([navSelectedTint], [navSelectedFill]).
  final Color? navSelectedBackground;

  /// Strength of the accent in the tint of the selected entry, 0…1.
  final double navSelectedTint;

  /// The bar along the selected entry; `null` means the accent of its section
  /// ([navSelectedBarOf]).
  final Color? navSelectedBar;

  /// Logo of the program at the top of the panel (its letters).
  final Color navBrand;

  /// The check mark of the logo in the panel; `null` means the colour of the
  /// letters ([navBrand]).
  final Color? navBrandTick;

  /// The letters of the logo on a sheet (the login card, a dialog); `null` means
  /// [navBrand] where it is legible there (`BrandLogo.colorOnSurface`).
  final Color? surfaceBrand;

  /// The check mark of the logo on a sheet; `null` means the colour of its
  /// letters.
  final Color? surfaceBrandTick;

  /// Lines of the panel.
  final Color navDivider;

  /// Background of the top bar (database, organization, period, search).
  final Color topBarBackground;

  /// Accents of the accounting areas in the panel; an empty map means no
  /// accents.
  final Map<AccountingArea, Color> accents;

  /// Accents of the areas on a page (the bar under the title, the series of a
  /// chart) when they differ from those of the panel (a dark panel takes
  /// lighter tones); if empty, the same as [accents].
  final Map<AccountingArea, Color> pageAccents;

  /// Accent of the section the current page belongs to: the shell puts it
  /// into the theme of the page ([withPageAccent]); `PageFrame` draws it
  /// under the title.
  final Color? pageAccent;

  /// Debit and credit sides (Дт / Кт) of entries.
  final Color debit;
  final Color credit;

  /// The grand total of a document («Всього») among its totals.
  final Color grandTotal;

  /// Text of a row marked for deletion (struck through by
  /// `GridStyle.deletedRowText`).
  final Color deletedRowText;

  /// Text of the header row of a grid.
  final Color gridHeaderText;

  /// Stripe of an odd row of a grid (`DsShape.gridStripes`).
  final Color gridStripe;

  /// Fill of a read-only field.
  final Color fieldReadOnlyFill;

  /// Border of an empty required field.
  final Color fieldRequiredEmpty;

  /// Text of a hint (placeholder) inside a field.
  final Color fieldHint;

  /// The focus: the frame of the current cell of a grid and the bar of the
  /// selected row of a focused grid.
  final Color focusRing;

  /// Veil over a dialog that has another dialog above it.
  final Color coveredVeil;

  /// Fill of everything that lies over the page: a dialog, a card of the
  /// cascade, a menu, the list that opens under a field (`RefSuggestList`). A
  /// theme with shadows keeps it `surface`; a theme without them makes it
  /// lighter than the page, so that the layer stands apart from the rows under
  /// it.
  final Color overlay;

  /// Background and text of a tooltip.
  final Color tooltip;
  final Color onTooltip;

  /// Colours of the series of a chart, in order: general, money,
  /// purchases, people, taxes, stock.
  final List<Color> chartSeries;

  /// The AI mark: the fill of the button that calls an assistant and of the
  /// mark in the header of its panel ([aiMark]), and the icon on it
  /// ([onAiMark]). One hue family in every theme (purple-magenta), unlike any
  /// button or accent of the program, so the user recognizes AI in any theme.
  /// The icon on the fill and the fill on the top bar meet AA.
  final Color aiMark;
  final Color onAiMark;

  /// The roles of the current theme; those of the default «virno» when
  /// a test builds a bare `ThemeData`.
  static DsColors of(BuildContext context) =>
      Theme.of(context).extension<DsColors>() ?? virno;

  /// The accent of accounting area [area] in the panel, or `null` if the theme
  /// has no accents. An area unknown to this client (`null`: a newer server
  /// named it) takes the neutral service hue.
  Color? accentOf(AccountingArea? area) {
    if (accents.isEmpty) return null;
    return accents[area] ?? accents[AccountingArea.service];
  }

  /// Accent of the accounting area [area] on a page.
  Color? pageAccentOf(AccountingArea? area) {
    if (pageAccents.isEmpty) return accentOf(area);
    return pageAccents[area] ?? pageAccents[AccountingArea.service];
  }

  /// The panel as it is painted: [navBackground], down to [navBackgroundEnd] if
  /// the theme has it.
  Decoration get navSurface => BoxDecoration(
    color: navBackgroundEnd == null ? navBackground : null,
    gradient: switch (navBackgroundEnd) {
      final end? => LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [navBackground, end],
      ),
      null => null,
    },
  );

  /// The light of the identity in the lower corner of the panel ([navGlow]),
  /// painted over [navSurface] and under the entries; `null` for none.
  Decoration? get navLight => switch (navGlow) {
    final glow? => BoxDecoration(
      gradient: RadialGradient(
        center: Alignment.bottomLeft,
        radius: 1.7,
        colors: [glow, glow.withValues(alpha: 0)],
      ),
    ),
    null => null,
  };

  /// Fill of the selected entry of [section] in the panel: the fill of the
  /// theme if it has one, else a tint of the section accent.
  Color navSelectedFill(SectionInfo section) =>
      navSelectedBackground ??
      Color.alphaBlend(
        (accentOf(section.accent) ?? navForeground).withValues(
          alpha: navSelectedTint,
        ),
        navBackground,
      );

  /// The bar along the selected entry of [section]: the colour of the theme if
  /// it has one, else the accent of the section; `null` means no bar.
  Color? navSelectedBarOf(SectionInfo section) =>
      navSelectedBar ?? accentOf(section.accent);

  /// Icon colour of the [section] entry: its accent, or the text colour.
  Color navIcon(SectionInfo section, {required bool selected}) {
    final accent = accentOf(section.accent);
    if (accent == null) return selected ? navSelectedForeground : navForeground;
    return selected ? navSelectedForeground : accent;
  }

  /// [theme] with the accent of [section] for the page, or with no accent if
  /// there is no section.
  ///
  /// The same [theme] and accent give the same object. The shell wraps its page
  /// in this theme every time it rebuilds for its own reasons (a help topic,
  /// the section to highlight), and a new `ThemeData`, whose [DsColors] equals
  /// only itself, would rebuild every widget of the page that reads the theme:
  /// the whole form of a document two or three times right after it appears.
  static ThemeData withPageAccent(ThemeData theme, SectionInfo? section) {
    final colors = theme.extension<DsColors>();
    final accent = section == null
        ? null
        : colors?.pageAccentOf(section.accent);
    if (colors == null || accent == colors.pageAccent) return theme;
    final key = (theme, accent);
    if (_withAccent[key] case final made?) return made;
    if (_withAccent.length >= _withAccentMax) _withAccent.clear();
    return _withAccent[key] = theme.copyWith(
      extensions: [
        for (final e in theme.extensions.values)
          if (e is! DsColors) e,
        colors._withPageAccent(accent),
      ],
    );
  }

  /// The themes made by [withPageAccent], keyed by the source theme and the
  /// accent. The key compares the theme by value, not identity: `Theme.of`
  /// returns a localized copy of the app theme from a small cache, so now and
  /// then it is a new but equal object (with the same [DsColors]).
  static final _withAccent = <(ThemeData, Color?), ThemeData>{};

  /// Room for a few themes times the areas; more entries mean a theme switched
  /// back and forth.
  static const _withAccentMax = 64;

  DsColors _withPageAccent(Color? accent) => DsColors(
    page: page,
    navBackground: navBackground,
    navBackgroundEnd: navBackgroundEnd,
    navGlow: navGlow,
    navForeground: navForeground,
    navMuted: navMuted,
    navSelectedForeground: navSelectedForeground,
    navSelectedBackground: navSelectedBackground,
    navSelectedTint: navSelectedTint,
    navSelectedBar: navSelectedBar,
    navBrand: navBrand,
    navBrandTick: navBrandTick,
    surfaceBrand: surfaceBrand,
    surfaceBrandTick: surfaceBrandTick,
    navDivider: navDivider,
    topBarBackground: topBarBackground,
    accents: accents,
    pageAccents: pageAccents,
    pageAccent: accent,
    debit: debit,
    credit: credit,
    grandTotal: grandTotal,
    deletedRowText: deletedRowText,
    gridHeaderText: gridHeaderText,
    gridStripe: gridStripe,
    fieldReadOnlyFill: fieldReadOnlyFill,
    fieldRequiredEmpty: fieldRequiredEmpty,
    fieldHint: fieldHint,
    focusRing: focusRing,
    coveredVeil: coveredVeil,
    overlay: overlay,
    tooltip: tooltip,
    onTooltip: onTooltip,
    chartSeries: chartSeries,
    aiMark: aiMark,
    onAiMark: onAiMark,
  );

  /// A copy with the given roles replaced (the page accent is kept; see
  /// [withPageAccent]).
  @override
  DsColors copyWith({
    Color? page,
    Color? navBackground,
    Color? navBackgroundEnd,
    Color? navGlow,
    Color? navForeground,
    Color? navMuted,
    Color? navSelectedForeground,
    Color? navSelectedBackground,
    double? navSelectedTint,
    Color? navSelectedBar,
    Color? navBrand,
    Color? navBrandTick,
    Color? surfaceBrand,
    Color? surfaceBrandTick,
    Color? navDivider,
    Color? topBarBackground,
    Map<AccountingArea, Color>? accents,
    Map<AccountingArea, Color>? pageAccents,
    Color? debit,
    Color? credit,
    Color? grandTotal,
    Color? deletedRowText,
    Color? gridHeaderText,
    Color? gridStripe,
    Color? fieldReadOnlyFill,
    Color? fieldRequiredEmpty,
    Color? fieldHint,
    Color? focusRing,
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
    navBackgroundEnd: navBackgroundEnd ?? this.navBackgroundEnd,
    navGlow: navGlow ?? this.navGlow,
    navForeground: navForeground ?? this.navForeground,
    navMuted: navMuted ?? this.navMuted,
    navSelectedForeground: navSelectedForeground ?? this.navSelectedForeground,
    navSelectedBackground: navSelectedBackground ?? this.navSelectedBackground,
    navSelectedTint: navSelectedTint ?? this.navSelectedTint,
    navSelectedBar: navSelectedBar ?? this.navSelectedBar,
    navBrand: navBrand ?? this.navBrand,
    navBrandTick: navBrandTick ?? this.navBrandTick,
    surfaceBrand: surfaceBrand ?? this.surfaceBrand,
    surfaceBrandTick: surfaceBrandTick ?? this.surfaceBrandTick,
    navDivider: navDivider ?? this.navDivider,
    topBarBackground: topBarBackground ?? this.topBarBackground,
    accents: accents ?? this.accents,
    pageAccents: pageAccents ?? this.pageAccents,
    pageAccent: pageAccent,
    debit: debit ?? this.debit,
    credit: credit ?? this.credit,
    grandTotal: grandTotal ?? this.grandTotal,
    deletedRowText: deletedRowText ?? this.deletedRowText,
    gridHeaderText: gridHeaderText ?? this.gridHeaderText,
    gridStripe: gridStripe ?? this.gridStripe,
    fieldReadOnlyFill: fieldReadOnlyFill ?? this.fieldReadOnlyFill,
    fieldRequiredEmpty: fieldRequiredEmpty ?? this.fieldRequiredEmpty,
    fieldHint: fieldHint ?? this.fieldHint,
    focusRing: focusRing ?? this.focusRing,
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
