import 'package:material_ui/material_ui.dart';

import '../../../models/sections.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «Вечірня» (`AppThemeVariant.evening`), the dark theme, uses the colours of
/// Monokai, the dark theme of VS Code. It is a warm graphite, not black: the
/// tables, the fields and the top bar have the colour of the Monokai editor,
/// the menu that of its side bar (#1E1F1C), the headers, cards and lists its
/// lighter shades (#49483E); the text is its warm white #F8F8F2. The accents
/// are the colours of its code: blue #66D9EF (the accent, Дт), yellow #E6DB74
/// (Кт, the name of the program, the star), orange #FD971F (attention, an empty
/// required field), green #A6E22E (done), pink #F92672 (errors, made lighter so
/// that it reads) and purple #AE81FF (pending). They are muted wherever they
/// fill a large area (the selected row, the containers of the states).
///
/// The code stays `evening`, so a previously chosen theme (`ui.theme`) is kept;
/// the former name «Вечорниці» still finds it in Ctrl+K
/// (`DsThemeSpec.formerLabels`).
///
/// Its shape: soft corners; no shadows (a shadow is not seen on a dark
/// background, so depth comes from a lighter surface and a line of
/// `outlineVariant`); a light veil over a covered dialog; page and dialog
/// titles of regular weight (light text on a dark background looks bolder);
/// accents of the areas from the Monokai palette, light enough to read on the
/// dark menu.
///
/// Print, the sheet of the print preview and the marks on a screenshot do not
/// follow a theme (`DsPaper`, `DsMarkup`): the sheet stays white paper.
abstract final class EveningTheme {
  // Graphite of Monokai: the page, the surface, the menu and their
  // lighter steps.
  static const _page = Color(0xFF22231E); // page, between menu and editor
  static const _editor = Color(0xFF272822); // surface, top bar: the editor
  static const _sideBar = Color(0xFF1E1F1C); // menu: the side bar
  static const _container = Color(0xFF2F302A);
  static const _lineHighlight = Color(0xFF3E3D32); // grid header, cards
  static const _selection = Color(0xFF49483E); // the highest step
  static const _stripe = Color(0xFF2C2D27);

  // Text: the warm white of Monokai; the secondary text and the hints are
  // its comment colour #75715E made lighter, so that they read.
  static const _text = Color(0xFFF8F8F2);
  static const _textVariant = Color(0xFFCFCBB8);
  static const _comment = Color(0xFFB0AA92);

  // The syntax colours of Monokai.
  static const _blue = Color(0xFF66D9EF); // the accent
  static const _yellow = Color(0xFFE6DB74); // the mark
  static const _orange = Color(0xFFFD971F);
  static const _green = Color(0xFFA6E22E);
  static const _pink = Color(0xFFFF80A2); // #F92672, light enough to read
  static const _purple = Color(0xFFBE9BFF); // #AE81FF, light enough to read

  static const _outline = Color(0xFF908C78);
  static const _outlineVariant = Color(0xFF49483E);

  /// Colour scheme, role by role. Roles that the palette does not set follow
  /// the default «chek chek»: the lowest container is the surface, the low one
  /// the page, the high one the header of a grid.
  static const scheme = ColorScheme(
    brightness: Brightness.dark,
    primary: _blue,
    onPrimary: _sideBar,
    // The selected row and the cursor of a list: the blue, muted for a large
    // area, yet a step lighter than a list (surfaceContainer).
    primaryContainer: Color(0xFF2E5862),
    onPrimaryContainer: Color(0xFFD9F6FC),
    secondary: Color(0xFFBDB8A4),
    onSecondary: _editor,
    // The total row and the days of a period in the calendar: a step lighter
    // than the background of a dialog, so they are seen.
    secondaryContainer: _selection,
    onSecondaryContainer: _text,
    tertiary: _purple,
    onTertiary: _sideBar,
    tertiaryContainer: Color(0xFF3B3352),
    onTertiaryContainer: Color(0xFFE8DEFF),
    error: _pink,
    onError: _sideBar,
    errorContainer: Color(0xFF4F1F2D),
    onErrorContainer: Color(0xFFFFD9E3),
    surface: _editor,
    onSurface: _text,
    surfaceDim: _page,
    surfaceBright: _selection,
    surfaceContainerLowest: _editor,
    surfaceContainerLow: _page,
    surfaceContainer: _container,
    surfaceContainerHigh: _lineHighlight,
    surfaceContainerHighest: _selection,
    onSurfaceVariant: _textVariant,
    outline: _outline,
    outlineVariant: _outlineVariant,
    // No shadows in this theme (DsShape: elevations 0, flat overlays).
    shadow: Color(0xFF000000),
    scrim: Color(0xFF000000),
    // The snack bar is inverted: light with dark text.
    inverseSurface: _text,
    onInverseSurface: _editor,
    inversePrimary: Color(0xFF1C7A8C),
    surfaceTint: _blue,
  );

  /// Green «done», orange «attention», the yellow star of a favourite
  /// report.
  static const tones = DsTones(
    success: _green,
    successContainer: Color(0xFF323D17),
    onSuccessContainer: Color(0xFFE3F5B8),
    warning: _orange,
    warningContainer: Color(0xFF4A3316),
    onWarningContainer: Color(0xFFFFE2BF),
    favourite: _yellow,
  );

  // Accents of the accounting areas: the colours of Monokai (with the
  // cyan and the gold of its terminal palette), light enough to read on
  // the dark menu.
  static const _accentGeneral = _blue; // «Головне»
  static const _accentMoney = Color(0xFFF4BF75); // банк і каса: gold
  static const _accentSales = _green; // продаж
  static const _accentPurchases = _orange; // закупівля
  static const _accentStock = _yellow; // склад
  static const _accentPeople = Color(0xFFAE81FF); // кадри, зарплата
  static const _accentTaxes = Color(0xFFFF6188); // ПДВ, податки
  static const _accentReporting = Color(0xFFA1EFE4); // звітність: cyan
  static const _accentService = Color(0xFFB8B3A0); // довідники

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _page,
    navBackground: _sideBar,
    navForeground: Color(0xFFD6D3C4),
    navMuted: Color(0xFF8F8A75),
    navSelectedForeground: Color(0xFFFFFFFF),
    // The selected entry: a tint of the accent of its section (24 %, since a
    // dark menu needs more than a light one) and a bar in that accent.
    navSelectedBackground: null,
    navSelectedTint: 0.24,
    navSelectedBar: null,
    // The name of the program, in the yellow of Monokai strings.
    navBrand: _yellow,
    navDivider: _lineHighlight,
    topBarBackground: _editor,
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
    // Дт is blue and Кт yellow: both are readable on the selected row, and
    // orange stays the colour of attention
    debit: _blue,
    credit: _yellow,
    grandTotal: _blue,
    // The comment colour of Monokai: a row marked for deletion.
    deletedRowText: Color(0xFFA59F85),
    gridHeaderText: Color(0xFFD6D3C4),
    // Stripes barely seen.
    gridStripe: _stripe,
    fieldReadOnlyFill: _container,
    // Orange border of an empty required field.
    fieldRequiredEmpty: _orange,
    fieldHint: _comment,
    focusRing: _blue,
    // White 6 %: a black veil is not seen on a dark background.
    coveredVeil: Color(0x0FFFFFFF),
    // With no shadows, the list under a field is as light as a card, so that it
    // stands apart from the rows of the page under it.
    overlay: _lineHighlight,
    // The tooltip is inverted, as the snack bar.
    tooltip: _text,
    onTooltip: _editor,
    chartSeries: [
      _accentGeneral,
      _accentMoney,
      _accentPurchases,
      _accentPeople,
      _accentTaxes,
      _accentStock,
    ],
    // The mark of AI: a light fuchsia with the graphite of the surface on
    // it, as light on the dark bar.
    aiMark: Color(0xFFF0ABFC),
    onAiMark: _editor,
  );

  /// Soft corners, no shadows, regular titles.
  static const shape = DsShape(
    radiusControl: 6,
    radiusCard: 10,
    radiusDialog: 12,
    radiusNavItem: 8,
    pillRadius: null,
    elevationMenu: 0,
    elevationCard: 0,
    elevationDialog: 0,
    flatOverlays: true,
    gridStripes: true,
    gridColumnRules: false,
    gridRowRules: false,
    gridFooterRule: GridFooterRule.single,
    gridSelectionBar: true,
    headingWeight: DsFontWeight.regular,
    statusPills: true,
  );

  static const spec = DsThemeSpec(
    code: 'evening',
    label: 'Вечірня',
    formerLabels: ['Вечорниці'],
    description:
        'Темна вечірня тема в кольорах Monokai: тепле графітове тло, '
        'світлий текст, блакитний акцент і жовті позначки, м\'які кути без '
        'тіней.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
  );
}
