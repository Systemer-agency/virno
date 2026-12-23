import 'package:material_ui/material_ui.dart';

import '../../../models/sections.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «chek chek» (`AppThemeVariant.chekchek`), the default theme of the program,
/// follows the identity of the product: a good universal default for many
/// people, in the product's own style, without the yellow side panel of 1С. The
/// name is drawn as in the logo, «chek chek»; in running text it is «chekchek».
///
/// Its shape (big rounded corners, pills, soft warm shadows, striped grids
/// without rules, a page darker than the sheets on it, a menu entry tinted by
/// its area) sits on a neutral base: white sheets, a page and a menu of a
/// barely warm light grey, and a dark burgundy-grey text for long work over
/// grids and figures. The colours of the identity are accents, not fills of
/// large areas:
///
/// - burgundy: the logo, the buttons, the links, «Всього»; the selected row is
///   a pale rose of it;
/// - paprika (deepened to `#D9452A`, 3 : 1 on every fill it is drawn on): the
///   cursor of a grid, the bar of the selected row, the focus;
/// - tangerine: the totals, the star, the action of a message.
///
/// The headings are in Inter Tight, the font of the identity; the body text,
/// the grids and the amounts stay in Liberation Sans, as in every theme
/// (`DsThemeSpec.headingFont`). Every text colour pair meets AA
/// (`themes-contrast.md`). Green means «done», amber «attention», crimson an
/// error, kept apart from the burgundy of links and the burnt orange of Кт.
abstract final class ChekchekTheme {
  // The brand identity colours.
  static const _white = Color(0xFFFFFFFF);
  static const _tangerine = Color(0xFFFE8A3D);
  static const _burgundy = Color(0xFF6C1021);

  // Wine burgundy, the accent of the program (buttons, links, «Всього»). It is
  // a shade lighter than the logo, so that a report full of linked figures
  // reads as dark, not red.
  static const _wine = Color(0xFF7D1A2E);

  // Paprika, deepened so that a frame reads on the selected row.
  static const _paprika = Color(0xFFD9452A);

  // Text: a dark burgundy-grey, not black.
  static const _ink = Color(0xFF2B1D20);
  static const _ink2 = Color(0xFF4A3A3D);
  static const _mute = Color(0xFF625457);
  static const _hint = Color(0xFF6F6264);

  // Neutral surfaces with a barely warm tint (no cream, no yellow).
  static const _sheet = _white; // grids, fields, the top bar
  static const _page = Color(0xFFF8F6F5); // the page under the sheets
  static const _mist = Color(0xFFF3EEEC); // the head of a grid, a dialog
  static const _crumb = Color(0xFFEAE3E0);
  static const _seam = Color(0xFFECE4E1); // the soft lines

  // The side menu: a very light warm grey, one plane with the page around the
  // white sheets, and neutral. A white menu would read brighter than the page,
  // which inverts the order.
  static const _menu = Color(0xFFF5F2F1);

  // Deep burgundy-grey: the tooltip and the snack bar.
  static const _night = Color(0xFF3A2328);

  // A warm grey shadow, never a black one.
  static const _shadow = Color(0xFF5A4448);

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _wine,
    onPrimary: _white,
    // The selected row of a grid: a pale rose of the burgundy.
    primaryContainer: Color(0xFFF7E6E8),
    onPrimaryContainer: Color(0xFF5A0D1B),
    // Secondary (tangerine, deepened): totals, a neutral selection.
    secondary: Color(0xFFA8520F),
    onSecondary: _white,
    secondaryContainer: Color(0xFFFFEBDC),
    onSecondaryContainer: Color(0xFF4A2408),
    // Tertiary (steel blue): «pending», a warning helper text.
    tertiary: Color(0xFF2D5D7C),
    onTertiary: _white,
    tertiaryContainer: Color(0xFFE1EDF5),
    onTertiaryContainer: Color(0xFF173A52),
    // A crimson, apart from the burgundy of a link.
    error: Color(0xFFB0183C),
    onError: _white,
    errorContainer: Color(0xFFFCDDE3),
    onErrorContainer: Color(0xFF5E0A1E),
    surface: _sheet,
    onSurface: _ink,
    surfaceDim: _crumb,
    surfaceBright: _sheet,
    surfaceContainerLowest: _sheet,
    surfaceContainerLow: _page,
    surfaceContainer: Color(0xFFF5F1F0),
    surfaceContainerHigh: _mist,
    surfaceContainerHighest: _crumb,
    onSurfaceVariant: _mute,
    // The border of a field: 3,29 : 1 on a dialog.
    outline: Color(0xFF8F807D),
    outlineVariant: _seam,
    shadow: _shadow,
    scrim: _shadow,
    // The snack bar: burgundy-grey with a tangerine action.
    inverseSurface: _night,
    onInverseSurface: _page,
    inversePrimary: _tangerine,
    surfaceTint: _wine,
  );

  /// A leafy «done», a honey «attention», a tangerine star.
  static const tones = DsTones(
    success: Color(0xFF28744A),
    successContainer: Color(0xFFDCF3E2),
    onSuccessContainer: Color(0xFF123F25),
    warning: Color(0xFF9A5A00),
    warningContainer: Color(0xFFFFEBC7),
    onWarningContainer: Color(0xFF4F2E00),
    favourite: Color(0xFFB86412),
  );

  // Accents of the accounting areas: of one family (as in the former
  // «Затишна»);
  // «Головне» in paprika, the other areas apart from it.
  static const _accentGeneral = Color(0xFFC2412A); // paprika: «Головне»
  static const _accentMoney = Color(0xFF1E7D70); // mint: банк і каса
  static const _accentSales = Color(0xFF8E1F33); // burgundy: продаж
  static const _accentPurchases = Color(0xFFB45A12); // tangerine: закупівля
  static const _accentStock = Color(0xFF8F6A00); // honey: склад
  static const _accentPeople = Color(0xFF7A3A8C); // violet: кадри, зарплата
  static const _accentTaxes = Color(0xFFC23A55); // raspberry: ПДВ, податки
  static const _accentReporting = Color(0xFF2A6CA8); // sky: звітність
  static const _accentService = Color(0xFF85695F); // cocoa: довідники

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _page,
    // The light menu down the whole height; the selected entry is a pill
    // tinted by the accent of its section, with a bar of it.
    navBackground: _menu,
    navForeground: _ink2,
    navMuted: Color(0xFF8F807D),
    navSelectedForeground: Color(0xFF2B1418),
    navSelectedBackground: null,
    navSelectedTint: 0.14,
    navSelectedBar: null,
    // The logo in the burgundy of the identity.
    navBrand: _burgundy,
    navDivider: _seam,
    topBarBackground: _sheet,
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
    pageAccents: {},
    pageAccent: null,
    // Дт steel teal, Кт burnt orange.
    debit: Color(0xFF1F6A73),
    credit: Color(0xFFA2441C),
    grandTotal: _wine,
    deletedRowText: _hint,
    gridHeaderText: _ink2,
    gridStripe: Color(0xFFFAF8F7),
    fieldReadOnlyFill: Color(0xFFF5F1F0),
    fieldRequiredEmpty: Color(0xFFC06A00),
    fieldHint: _hint,
    focusRing: _paprika,
    // Burgundy-grey 18 %: a warm veil, not a grey one.
    coveredVeil: Color(0x2E3A2328),
    overlay: _sheet,
    tooltip: _night,
    onTooltip: _page,
    chartSeries: [
      _accentGeneral,
      _accentMoney,
      _accentPurchases,
      _accentPeople,
      _accentTaxes,
      _accentStock,
    ],
    // The colour of the AI mark: a magenta-plum, distinct from the accent
    // burgundy and the violet of «Люди»; white on it has a contrast of 7,0 : 1.
    aiMark: Color(0xFF9C1F8F),
    onAiMark: _white,
  );

  /// Big rounded corners, pills, soft warm shadows; striped grids without rules
  /// (`DsShape.chekchek`).
  static const shape = DsShape.chekchek;

  static const spec = DsThemeSpec(
    code: 'chekchek',
    label: 'chekchek',
    description:
        'Типова, фірмовий вигляд chekchek: світле нейтральне тло, бордові '
        'кнопки й посилання, паприковий курсор, великі заокруглення, '
        'заголовки шрифтом Inter Tight.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
    headingFont: DsFont.brand,
    labelAsWordmark: true,
  );
}
