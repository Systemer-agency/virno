import 'package:material_ui/material_ui.dart';

import '../../../models/sections.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «Каламар» (`AppThemeVariant.inkwell`): the ledger book of a bookkeeper.
/// Ivory paper ruled with pale blue-grey lines, entries in blue-black ink,
/// negatives in red ink, a red rule under the head of the page (the printed
/// rule of a ledger sheet) and a double rule of ink above the totals. The menu
/// is the heavier card of the book's cover board. Nothing in the theme is green
/// except the verdigris ink of «done».
///
/// The red ink is the `error` tone, so the negative figures of a report
/// (`ReportCellStyle.NEGATIVE`) and field errors get the bookkeeper's red
/// without a separate role. The ruling uses a different, paler printed red,
/// only for the rule under the head of a page (`pageAccents`).
abstract final class InkwellTheme {
  // Inks.
  static const _blueInk = Color(0xFF2B3F8C);
  static const _redInk = Color(0xFFA3261C);
  // Blue-black: the text is ink, not printed black.
  static const _ink = Color(0xFF1E2240);
  static const _inkMuted = Color(0xFF4A4E66);
  static const _graphite = Color(0xFF585D74);

  // Paper, card and the ruling.
  static const _white = Color(0xFFFFFFFF);
  static const _paper = Color(0xFFFDFAF1); // a sheet: grids, fields, cards
  static const _page = Color(0xFFF7F2E5); // the page of the book under it
  static const _head = Color(0xFFEEE7D5); // the printed head of a column
  static const _paperDim = Color(0xFFE4DCC8);
  static const _board = Color(0xFFEAE1CA); // the cover board: the menu
  static const _rule = Color(0xFFC4CCD8); // the blue-grey rule of a ledger
  // The printed red rule of a ledger sheet: under the head of a page.
  static const _redRule = Color(0xFFB8463D);

  // A field hint also reads on the head colour, which is the background of a
  // dialog (5,26 : 1).
  static const _hint = Color(0xFF5A5D70);
  static const _menuText = Color(0xFF2B2E45);
  static const _inverse = Color(0xFF262A44);

  // A sepia shadow rather than a black one: paper on paper.
  static const _shadow = Color(0xFF3B3122);

  /// Colour scheme, role by role. The roles the palette does not set are
  /// derived as in the default «virno»: the lowest container is the paper,
  /// the low one the page, the high one the grid header, the scrim the shadow,
  /// the tint the ink.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _blueInk,
    onPrimary: _white,
    // The selected row of a grid: a wash of blue pencil over the paper.
    primaryContainer: Color(0xFFDDE3F3),
    onPrimaryContainer: Color(0xFF1A2659),
    // Secondary (graphite): totals, neutral selection.
    secondary: _graphite,
    onSecondary: _white,
    secondaryContainer: Color(0xFFEFE7D3),
    onSecondaryContainer: Color(0xFF23263A),
    // Tertiary (violet ink): «pending», a warning helper text.
    tertiary: Color(0xFF5B3C88),
    onTertiary: _white,
    tertiaryContainer: Color(0xFFECE4F2),
    onTertiaryContainer: Color(0xFF2E1A4E),
    error: _redInk,
    onError: _white,
    errorContainer: Color(0xFFF6DCD4),
    onErrorContainer: Color(0xFF5A130D),
    surface: _paper,
    onSurface: _ink,
    surfaceDim: _paperDim,
    surfaceBright: _paper,
    surfaceContainerLowest: _paper,
    surfaceContainerLow: _page,
    surfaceContainer: Color(0xFFF1EADA),
    surfaceContainerHigh: _head,
    surfaceContainerHighest: _paperDim,
    onSurfaceVariant: _inkMuted,
    // The border of a field: 3,55 : 1 on the head colour of a dialog, 4,20
    // on the paper.
    outline: Color(0xFF74788A),
    outlineVariant: _rule,
    shadow: _shadow,
    scrim: _shadow,
    inverseSurface: _inverse,
    onInverseSurface: _page,
    inversePrimary: Color(0xFFA9B6EA),
    surfaceTint: _blueInk,
  );

  /// Verdigris «done»: a blue-green ink, the only green of the theme, used as a
  /// meaning, not a surface; ochre «attention» and the star of a favourite
  /// report.
  static const tones = DsTones(
    success: Color(0xFF1F6457),
    successContainer: Color(0xFFDCEAE6),
    onSuccessContainer: Color(0xFF123B33),
    warning: Color(0xFF8A5600),
    warningContainer: Color(0xFFF4E4C1),
    onWarningContainer: Color(0xFF4A2F00),
    favourite: Color(0xFF9A6E00),
  );

  // Accents of the accounting areas: the inks of a writing desk, dark and
  // quiet on the board of the menu.
  static const _accentGeneral = _blueInk; // blue ink: «Головне»
  static const _accentMoney = Color(0xFF17606B); // Prussian teal: банк і каса
  static const _accentSales = Color(0xFF4E3F96); // indigo: продаж
  static const _accentPurchases = Color(0xFF9A4A1B); // sienna: закупівля
  static const _accentStock = Color(0xFF7D5A12); // ochre: склад
  static const _accentPeople = Color(0xFF7A3870); // plum: кадри, зарплата
  static const _accentTaxes = Color(0xFF8C2B3A); // wine: ПДВ, податки
  static const _accentReporting = Color(0xFF2D5D8C); // steel: звітність
  static const _accentService = _graphite; // graphite: довідники

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _page,
    // The cover board; the selected entry is tinted by the accent of its
    // section and marked by a bar of blue ink.
    navBackground: _board,
    navForeground: _menuText,
    navMuted: Color(0xFF7A7262),
    navSelectedForeground: Color(0xFF1A1C30),
    navSelectedBackground: null,
    navSelectedTint: 0.12,
    navSelectedBar: _blueInk,
    navBrand: _blueInk,
    navDivider: Color(0xFFD2C6AA),
    topBarBackground: _paper,
    accents: {
      AccountingArea.general: _accentGeneral,
      AccountingArea.money: _accentMoney,
      AccountingArea.sales: _accentSales,
      AccountingArea.purchases: _accentPurchases,
      AccountingArea.stock: _accentStock,
      AccountingArea.people: _accentPeople,
      AccountingArea.taxes: _accentTaxes,
      AccountingArea.reporting: _accentReporting,
      AccountingArea.service: _accentService,
    },
    // The rule under the head of every page is the printed red rule of a ledger
    // sheet, in every area: the menu shows the area.
    pageAccents: {
      AccountingArea.general: _redRule,
      AccountingArea.money: _redRule,
      AccountingArea.sales: _redRule,
      AccountingArea.purchases: _redRule,
      AccountingArea.stock: _redRule,
      AccountingArea.people: _redRule,
      AccountingArea.taxes: _redRule,
      AccountingArea.reporting: _redRule,
      AccountingArea.service: _redRule,
    },
    pageAccent: null,
    debit: Color(0xFF1F4F6E),
    credit: Color(0xFF8A3A14),
    grandTotal: _blueInk,
    deletedRowText: Color(0xFF67647A),
    gridHeaderText: _menuText,
    // No stripes in a ruled book (DsShape.gridStripes is off); the role is
    // still the theme's.
    gridStripe: Color(0xFFF8F3E6),
    fieldReadOnlyFill: Color(0xFFF4EEDF),
    fieldRequiredEmpty: Color(0xFFA86500),
    fieldHint: _hint,
    focusRing: _blueInk,
    // Black 18 %.
    coveredVeil: Color(0x2E000000),
    // The list under a field is set off by its shadow, so it uses the surface
    // colour itself.
    overlay: _paper,
    tooltip: _inverse,
    onTooltip: _page,
    chartSeries: [
      _accentGeneral,
      _accentMoney,
      _accentPurchases,
      _accentPeople,
      _accentTaxes,
      _accentStock,
    ],
    // The AI mark: a magenta ink, distinct from the plum of «Люди» and the
    // violet of «очікує»; the paper on it has a contrast of 7,2 : 1.
    aiMark: Color(0xFF8B1E9E),
    onAiMark: _paper,
  );

  /// The shape: slightly rounded corners, soft sepia shadows, ruled grids (a
  /// line under every row, vertical rules, a double rule of ink above the
  /// totals) and no stripes.
  static const shape = DsShape(
    radiusControl: 3,
    radiusCard: 4,
    radiusDialog: 6,
    radiusNavItem: 3,
    // A status pill takes the radius of a control.
    pillRadius: 3,
    elevationSurface: 0,
    elevationMenu: 8,
    elevationCard: 12,
    elevationDialog: 6,
    flatOverlays: false,
    gridStripes: false,
    gridColumnRules: true,
    gridRowRules: true,
    gridFooterRule: GridFooterRule.doubled,
    gridSelectionBar: true,
    headingWeight: DsFontWeight.strong,
    statusPills: true,
  );

  static const spec = DsThemeSpec(
    code: 'inkwell',
    label: 'Каламар',
    description:
        'Облікова книга: кремовий папір із сіро-синіми графами, записи '
        'синім чорнилом, від\'ємне — червоним, червона риска під заголовком '
        'сторінки й подвійна риска над підсумком.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
  );
}
