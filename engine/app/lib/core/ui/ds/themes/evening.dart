import 'package:material_ui/material_ui.dart';

import '../../../models/sections.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «Вечірня» (`AppThemeVariant.evening`), the dark theme: the identity of
/// virno at night. The page is a fir so deep that it is almost black, the sheets
/// on it are a step lighter, a dialog, a menu and the header of a table another
/// step; the text is a cool white. Mint is the fir of the buttons and the links,
/// light enough to read; crocus stays the ink of the identity, as in the light
/// theme: the selected section, the cursor of a grid, the focus. The colours of
/// meaning are the same hues made light: green «done», amber «attention», coral
/// for errors, blue for pending. They are muted wherever they fill a large area
/// (the selected row, the containers of the states).
///
/// The code stays `evening`, so a previously chosen theme (`ui.theme`) is kept;
/// the former name «Вечорниці» still finds it in Ctrl+K
/// (`DsThemeSpec.formerLabels`).
///
/// Its shape is that of «virno» without the shadows (a shadow is not seen on a
/// dark background, so depth comes from a lighter surface and a line of
/// `outlineVariant`), with a light veil over a covered dialog and page titles of
/// medium weight (light text on a dark background looks bolder).
///
/// Print, the sheet of the print preview and the marks on a screenshot do not
/// follow a theme (`DsPaper`, `DsMarkup`): the sheet stays white paper.
abstract final class EveningTheme {
  // The night fir: the menu, the page, the surface and their lighter steps.
  static const _night = Color(0xFF0A1210); // the bottom of the menu
  static const _page = Color(0xFF0E1715); // the page
  static const _sheet = Color(0xFF14201D); // surface, top bar
  static const _stripe = Color(0xFF172421);
  static const _container = Color(0xFF192723);
  static const _raised = Color(0xFF1D2C28); // grid header, dialogs, menus
  static const _highest = Color(0xFF2A3C37);

  // Text: a cool white; the secondary text and the hints are its mutes.
  static const _text = Color(0xFFE9F0EC);
  static const _textVariant = Color(0xFFAFBDB6);
  static const _hint = Color(0xFF93A39B);

  // The accents of the identity, light enough to read.
  static const _mint = Color(0xFF7FDDB9); // the fir of buttons and links
  static const _crocus = Color(0xFFB9A5F5); // the ink: focus, cursor
  static const _onLight = Color(0xFF05261C); // the text on mint

  static const _blue = Color(0xFF8FC7F7); // Дт
  static const _peach = Color(0xFFF2BA84); // Кт
  static const _amber = Color(0xFFF2B75E);
  static const _green = Color(0xFF7DDC9F);
  static const _coral = Color(0xFFFF9F99);

  static const _outline = Color(0xFF6F857C);
  static const _outlineVariant = Color(0xFF2B3D37);

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.dark,
    primary: _mint,
    onPrimary: _onLight,
    // The selected row and the cursor of a list: the crocus, muted for a large
    // area, yet a step lighter than a list (surfaceContainer).
    primaryContainer: Color(0xFF463F78),
    onPrimaryContainer: Color(0xFFE6DFFF),
    secondary: Color(0xFFA9BDB4),
    onSecondary: _sheet,
    // The total row and the days of a period in the calendar: a step lighter
    // than the background of a dialog, so they are seen.
    secondaryContainer: Color(0xFF274239),
    onSecondaryContainer: Color(0xFFDDF2E8),
    tertiary: Color(0xFF93C1F2),
    onTertiary: Color(0xFF0A2036),
    tertiaryContainer: Color(0xFF1C3650),
    onTertiaryContainer: Color(0xFFD5E8FC),
    error: _coral,
    onError: Color(0xFF3A0A0A),
    errorContainer: Color(0xFF4C2022),
    onErrorContainer: Color(0xFFFFDAD6),
    surface: _sheet,
    onSurface: _text,
    surfaceDim: _page,
    surfaceBright: _highest,
    surfaceContainerLowest: _sheet,
    surfaceContainerLow: _page,
    surfaceContainer: _container,
    surfaceContainerHigh: _raised,
    surfaceContainerHighest: _highest,
    onSurfaceVariant: _textVariant,
    outline: _outline,
    outlineVariant: _outlineVariant,
    // No shadows in this theme (DsShape: elevations 0, flat overlays).
    shadow: Color(0xFF000000),
    scrim: Color(0xFF000000),
    // The snack bar is inverted: light with dark text.
    inverseSurface: _text,
    onInverseSurface: _sheet,
    inversePrimary: Color(0xFF17594A),
    surfaceTint: _mint,
  );

  /// Green «done», amber «attention», the gold star of a favourite report.
  static const tones = DsTones(
    success: _green,
    successContainer: Color(0xFF173D29),
    onSuccessContainer: Color(0xFFC4F3D4),
    warning: _amber,
    warningContainer: Color(0xFF463413),
    onWarningContainer: Color(0xFFFFE4B5),
    favourite: Color(0xFFF0CF5B),
  );

  // Accents of the accounting areas: the hues of «virno», light enough to read
  // on the dark menu and as the series of a chart on a dark sheet.
  static const _accentGeneral = Color(0xFF67D6A9); // «Головне»
  static const _accentMoney = Color(0xFF7DB8F5); // банк і каса
  static const _accentSales = Color(0xFFB3D977); // продаж
  static const _accentPurchases = Color(0xFFF3A766); // закупівля
  static const _accentStock = Color(0xFFE3CC62); // склад
  static const _accentPeople = Color(0xFFB9A5F5); // кадри, зарплата
  static const _accentTaxes = Color(0xFFF28DB3); // ПДВ, податки
  static const _accentReporting = Color(0xFF7FD3DC); // звітність
  static const _accentService = Color(0xFFA6B8AF); // довідники

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _page,
    navBackground: Color(0xFF12201C),
    navBackgroundEnd: _night,
    navGlow: Color(0x2679DDB6),
    navForeground: Color(0xFFD3DED9),
    navMuted: Color(0xFF7D9087),
    navSelectedForeground: Color(0xFF17201D),
    // The selected section: the crocus block of the identity, as in «virno».
    navSelectedBackground: Color(0xFFC8B6F6),
    navSelectedTint: 0.24,
    navSelectedBar: Color(0xFF5A3FBF),
    // The logo: white letters and a crocus check mark on every surface.
    navBrand: Color(0xFFFFFFFF),
    navBrandTick: Color(0xFFC8B6F6),
    surfaceBrand: Color(0xFFFFFFFF),
    surfaceBrandTick: Color(0xFFC8B6F6),
    navDivider: Color(0xFF22332D),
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
    debit: _blue,
    credit: _peach,
    grandTotal: _mint,
    deletedRowText: _hint,
    gridHeaderText: Color(0xFFC9D6CF),
    // Stripes barely seen.
    gridStripe: _stripe,
    fieldReadOnlyFill: _container,
    // The amber border of an empty required field.
    fieldRequiredEmpty: _amber,
    fieldHint: _hint,
    focusRing: _crocus,
    // White 6 %: a black veil is not seen on a dark background.
    coveredVeil: Color(0x0FFFFFFF),
    // With no shadows, a layer over the page is a step lighter than a sheet, so
    // that it stands apart from the rows under it.
    overlay: _raised,
    // The tooltip is inverted, as the snack bar.
    tooltip: _text,
    onTooltip: _sheet,
    chartSeries: [
      _accentGeneral,
      _accentMoney,
      _accentPurchases,
      _accentPeople,
      _accentTaxes,
      _accentStock,
    ],
    // The mark of AI: a light fuchsia with the night fir on it, as light on the
    // dark bar.
    aiMark: Color(0xFFF0ABFC),
    onAiMark: _sheet,
  );

  /// The corners of «virno», no shadows, titles of medium weight.
  static const shape = DsShape(
    radiusControl: DsRadius.control,
    radiusCard: DsRadius.card,
    radiusDialog: DsRadius.dialog,
    radiusNavItem: DsRadius.navItem,
    pillRadius: null,
    elevationSurface: 0,
    elevationMenu: 0,
    elevationCard: 0,
    elevationDialog: 0,
    flatOverlays: true,
    gridStripes: true,
    gridColumnRules: false,
    gridRowRules: false,
    gridFooterRule: GridFooterRule.single,
    gridSelectionBar: true,
    headingWeight: DsFontWeight.medium,
    statusPills: true,
  );

  static const spec = DsThemeSpec(
    code: 'evening',
    label: 'Вечірня',
    formerLabels: ['Вечорниці'],
    description:
        'Темна тема virno: глибоке смарагдово-чорне тло, м\'ятні кнопки '
        'й посилання, крокусовий курсор і вибраний розділ, картки без '
        'тіней.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
  );
}
