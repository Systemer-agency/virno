import 'package:material_ui/material_ui.dart';

import '../../../models/sections.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tone.dart';
import '../tokens/ds_tokens.dart';
import 'ds_theme_spec.dart';

/// «Скарбниця» (`AppThemeVariant.treasury`), a financial, corporate theme: the
/// ledger of a bank or a treasury. Everything is even and ruled, with colour
/// only where it carries a meaning: a dark navy menu with a brass bar along the
/// selected entry, a white working area on a cool grey page, ruled grids with a
/// thick rule above the totals, small even corners as on a bank's form.
///
/// It has small even radii (6 / 8 / 10), an inset menu entry with the brass
/// bar, muted icons of one tone family and light rules, with the navy, the
/// brass, the ink blue and the ruled grids. Corners of 2 px would read as an
/// unstyled form beside the other themes, a square band on the selected entry
/// as a list of an old desktop, saturated icons on the navy as a garland, and
/// grey rules on every column as a net.
///
/// The contrast of every pair is checked by
/// `engine/app/test/core/theme/theme_contrast_test.dart`.
abstract final class TreasuryTheme {
  // Ink blue: the accent, the focus, «Всього».
  static const _primary = Color(0xFF1F4E8C);
  static const _primaryContainer = Color(0xFFDCE6F4);

  // The navy menu and its brass mark.
  static const _navy = Color(0xFF14243D);
  static const _navySelected = Color(0xFF25406A);
  static const _brass = Color(0xFFD9A441);

  // Cool greys of the working area.
  static const _white = Color(0xFFFFFFFF);
  static const _page = Color(0xFFEEF1F5);
  static const _stripe = Color(0xFFF5F7FA);
  static const _container = Color(0xFFEAEEF3);
  static const _gridHeader = Color(0xFFE1E6ED);
  static const _containerHighest = Color(0xFFD5DCE5);
  // The rules of a grid and the borders of a card: light, a net only seen
  // when looked for.
  static const _outlineVariant = Color(0xFFD6DDE6);
  static const _outline = Color(0xFF7A8492);
  static const _hint = Color(0xFF5F6977);
  // A field hint also reads on the grid header colour, which is the background
  // of a dialog (4,56 : 1).
  static const _fieldHint = Color(0xFF5E6775);
  static const _slate = Color(0xFF5A6575);
  static const _ink = Color(0xFF141B26);
  static const _inverse = Color(0xFF1B2433);

  /// Colour scheme, set role by role. Roles that the table has no row for are
  /// derived as in the default «virno»: the lowest container is the
  /// surface, the low one the page, the high one the header of a grid, the
  /// scrim the shadow, the tint the accent.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _primary,
    onPrimary: _white,
    primaryContainer: _primaryContainer,
    onPrimaryContainer: Color(0xFF0F2A4D),
    // Secondary (slate): totals, neutral selection.
    secondary: _slate,
    onSecondary: _white,
    secondaryContainer: Color(0xFFE9EDF2),
    onSecondaryContainer: Color(0xFF17202B),
    // Tertiary (petrol): «pending», a warning helper text.
    tertiary: Color(0xFF0B6680),
    onTertiary: _white,
    tertiaryContainer: Color(0xFFDDEFF5),
    onTertiaryContainer: Color(0xFF073D4D),
    error: Color(0xFFB3261E),
    onError: _white,
    errorContainer: Color(0xFFF9DEDC),
    onErrorContainer: Color(0xFF5C1210),
    surface: _white,
    onSurface: _ink,
    surfaceDim: _containerHighest,
    surfaceBright: _white,
    surfaceContainerLowest: _white,
    surfaceContainerLow: _page,
    surfaceContainer: _container,
    surfaceContainerHigh: _gridHeader,
    surfaceContainerHighest: _containerHighest,
    onSurfaceVariant: Color(0xFF4A5463),
    outline: _outline,
    outlineVariant: _outlineVariant,
    // The few shadows of the theme are navy, not black.
    shadow: _navy,
    scrim: _navy,
    inverseSurface: _inverse,
    onInverseSurface: _page,
    inversePrimary: Color(0xFFA9C3E8),
    surfaceTint: _primary,
  );

  /// Green «done» and amber «attention», the star of a favourite report:
  /// a shade dark, as on a printed statement.
  static const tones = DsTones(
    // 4,58 : 1 on the background of a dialog, 5,74 on white.
    success: Color(0xFF1D753A),
    successContainer: Color(0xFFDDF1E3),
    onSuccessContainer: Color(0xFF0F3D1E),
    warning: Color(0xFF965800),
    warningContainer: Color(0xFFFFF0D6),
    onWarningContainer: Color(0xFF4F2E00),
    favourite: Color(0xFFB07A00),
  );

  // Accents of the accounting areas on the navy menu: muted light tones of one
  // family, so that an icon reads on #14243D (≥ 3 : 1, on the selected entry
  // too) and the menu does not look like a garland.
  static const _menuAccents = {
    AccountingArea.general: Color(0xFF7FA6E0),
    AccountingArea.money: Color(0xFF5FB8AE),
    AccountingArea.sales: Color(0xFF72B88E),
    AccountingArea.purchases: Color(0xFFD99A6A),
    AccountingArea.stock: Color(0xFFCDAE62),
    AccountingArea.people: Color(0xFFA795DB),
    AccountingArea.taxes: Color(0xFFD98A9E),
    AccountingArea.reporting: Color(0xFF6FAED6),
    AccountingArea.service: Color(0xFF98A5B8),
  };

  // The same hues for a white page (the bar under a title, the series of a
  // chart), in dark tones so that a bar reads on white (≥ 3 : 1).
  static const _pageGeneral = _primary;
  static const _pageMoney = Color(0xFF0F766E);
  static const _pageSales = Color(0xFF15803D);
  static const _pagePurchases = Color(0xFFC2410C);
  static const _pageStock = Color(0xFFA16207);
  static const _pagePeople = Color(0xFF6D28D9);
  static const _pageTaxes = Color(0xFFBE123C);
  static const _pageReporting = Color(0xFF0369A1);
  static const _pageService = _slate;

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _page,
    // The navy menu carries the character of the theme; the rest is white and
    // grey.
    navBackground: _navy,
    navForeground: Color(0xFFC9D3E1),
    navMuted: Color(0xFF8593A8),
    navSelectedForeground: _white,
    // The selected entry is a solid fill with a brass bar, the same in
    // every section.
    navSelectedBackground: _navySelected,
    // Not used, because the theme has its own fill for the selected entry.
    navSelectedTint: 0.12,
    navSelectedBar: _brass,
    navBrand: _white,
    navDivider: Color(0xFF2B3E5C),
    topBarBackground: _white,
    accents: _menuAccents,
    pageAccents: {
      AccountingArea.general: _pageGeneral,
      AccountingArea.money: _pageMoney,
      AccountingArea.sales: _pageSales,
      AccountingArea.purchases: _pagePurchases,
      AccountingArea.stock: _pageStock,
      AccountingArea.people: _pagePeople,
      AccountingArea.taxes: _pageTaxes,
      AccountingArea.reporting: _pageReporting,
      AccountingArea.service: _pageService,
    },
    pageAccent: null,
    debit: Color(0xFF0E5A73),
    credit: Color(0xFF8A3B12),
    grandTotal: _primary,
    deletedRowText: _hint,
    gridHeaderText: Color(0xFF232D3B),
    gridStripe: _stripe,
    fieldReadOnlyFill: Color(0xFFF2F4F7),
    fieldRequiredEmpty: Color(0xFFB86E00),
    fieldHint: _fieldHint,
    focusRing: _primary,
    // Black 18 %, as in every light theme.
    coveredVeil: Color(0x2E000000),
    // The list under a field is set off by its shadow, so it uses the surface
    // colour itself.
    overlay: _white,
    tooltip: _inverse,
    onTooltip: _page,
    // The page accents, since a chart is drawn on a white page.
    chartSeries: [
      _pageGeneral,
      _pageMoney,
      _pagePurchases,
      _pagePeople,
      _pageTaxes,
      _pageStock,
    ],
    // The AI mark: a deep fuchsia next to the navy and the brass; white on it
    // has a contrast of 8,2 : 1.
    aiMark: Color(0xFF86198F),
    onAiMark: _white,
  );

  /// Small even corners, almost no shadows, ruled grids (themes-plan.md
  /// §2.6).
  static const shape = DsShape(
    radiusControl: 6,
    radiusCard: 8,
    radiusDialog: 10,
    // A menu entry is an inset band with the brass bar.
    radiusNavItem: 6,
    // A status is a label with small corners, not a pill-shaped badge.
    pillRadius: 4,
    // A list and a card of the cascade lie flat, outlined by a line of
    // `outlineVariant` (flatOverlays) with a hint of a shadow; a dialog has
    // a light navy shadow.
    elevationSurface: 0,
    elevationMenu: 2,
    elevationCard: 2,
    elevationDialog: 4,
    flatOverlays: true,
    gridStripes: true,
    // Ruled as a ledger: painted rules between the columns and a thick
    // rule of the accent above the totals.
    gridColumnRules: true,
    gridRowRules: false,
    gridFooterRule: GridFooterRule.thick,
    gridSelectionBar: true,
    headingWeight: DsFontWeight.strong,
    statusPills: true,
  );

  static const spec = DsThemeSpec(
    code: 'treasury',
    label: 'Скарбниця',
    description:
        'Строгий банківський вигляд: темно-синє меню з латунною позначкою, '
        'біла робоча зона, таблиці з тонкими графами між колонками, '
        'невеликі рівні заокруглення.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
  );
}
