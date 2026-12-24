import 'package:material_ui/material_ui.dart';

import '../../../models/sections.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «virno» (`AppThemeVariant.virno`), the default theme of the program, follows
/// the identity of the product (`docs/brand/`): a good universal default for
/// many people, without the yellow side panel of 1С. In the list of themes its
/// name is drawn as the logo.
///
/// White sheets lie on a very light misty page, each with a hairline border and
/// a soft shadow of the fir; beside them stands a deep fir menu that darkens to
/// its bottom, with a light of the crocus in its corner. The identity has one
/// accent, the violet ink of the check mark in the logo, and it marks one thing
/// at a time:
///
/// - crocus, the ink on the fir: the check mark of the logo and the selected
///   section of the menu;
/// - violet, the ink on the white: the check mark of the logo, the cursor of a
///   grid, the bar of the selected row, the focus;
/// - fir: the buttons, the links, «Всього». It is lighter than the fir of the
///   menu, so that a report full of linked figures reads apart from the text.
///
/// Every text colour pair meets AA (`themes-contrast.md`). Дт is blue and Кт is
/// brown, apart from the green of «done» and the red of an error.
abstract final class VirnoTheme {
  // The colours of the identity: fir, crocus, coal, white.
  static const _fir = Color(0xFF12382F);
  static const _crocus = Color(0xFFC8B6F6);
  static const _coal = Color(0xFF17201D);
  static const _white = Color(0xFFFFFFFF);

  // The fir of buttons and links, a step lighter than the menu.
  static const _firLight = Color(0xFF17594A);

  // The violet ink on the white: the check mark of the logo and a frame that
  // reads on the selected row.
  static const _ink = Color(0xFF5A3FBF);

  // The mist of the identity, lighter where a large area lies under the sheets.
  static const _page = Color(0xFFF5F8F7);
  static const _mist = Color(0xFFF2F6F4); // the head of a grid
  static const _haze = Color(0xFFE3EAE6);
  static const _seam = Color(0xFFE0E7E3); // the hairlines
  static const _mute = Color(0xFF55635D);
  static const _hint = Color(0xFF65726C);
  static const _ink2 = Color(0xFF3A4742);

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _firLight,
    onPrimary: _white,
    // The selected row of a grid: a pale crocus.
    primaryContainer: Color(0xFFECE8FD),
    onPrimaryContainer: Color(0xFF2B1F5C),
    // Secondary (a grey fir): totals, a neutral selection.
    secondary: Color(0xFF4F665D),
    onSecondary: _white,
    secondaryContainer: Color(0xFFE2EEE8),
    onSecondaryContainer: Color(0xFF14322A),
    // Tertiary (blue): «pending», a warning helper text.
    tertiary: Color(0xFF2F5D8C),
    onTertiary: _white,
    tertiaryContainer: Color(0xFFE1ECF8),
    onTertiaryContainer: Color(0xFF16375A),
    error: Color(0xFFB3261E),
    onError: _white,
    errorContainer: Color(0xFFFCE3E0),
    onErrorContainer: Color(0xFF5E1210),
    surface: _white,
    onSurface: _coal,
    surfaceDim: _haze,
    surfaceBright: _white,
    surfaceContainerLowest: _white,
    surfaceContainerLow: _page,
    surfaceContainer: Color(0xFFF0F4F2),
    surfaceContainerHigh: _mist,
    surfaceContainerHighest: _haze,
    onSurfaceVariant: _mute,
    // The border of a field: 3,07 : 1 on the page.
    outline: Color(0xFF84918B),
    outlineVariant: _seam,
    // See-through: Material draws a shadow of a dense colour as a dark edge.
    shadow: Color(0x7012382F),
    scrim: Color(0xFF0B211B),
    // The snack bar: fir with a crocus action, as the menu.
    inverseSurface: _fir,
    onInverseSurface: Color(0xFFF2F5F1),
    inversePrimary: _crocus,
    surfaceTint: _firLight,
  );

  /// A leaf green «done», an ochre «attention», an old gold star.
  static const tones = DsTones(
    success: Color(0xFF1E7347),
    successContainer: Color(0xFFDFF4E8),
    onSuccessContainer: Color(0xFF0F3D26),
    warning: Color(0xFF8A5A00),
    warningContainer: Color(0xFFFDF0D2),
    onWarningContainer: Color(0xFF4A2F00),
    favourite: Color(0xFF9A7400),
  );

  // Accents of the accounting areas on a white page (the bar under a title, the
  // series of a chart). The six hues of a chart are told apart by readers with
  // a colour vision deficiency as well.
  static const _general = Color(0xFF0F7A54);
  static const _money = Color(0xFF2A72C0);
  static const _sales = Color(0xFF4F7F1E);
  static const _purchases = Color(0xFFB35C12);
  static const _stock = Color(0xFF8A7410);
  static const _people = Color(0xFF6A4FC4);
  static const _taxes = Color(0xFFB0386A);
  static const _reporting = Color(0xFF2F5D8C);
  static const _service = Color(0xFF64736C);

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _page,
    navBackground: Color(0xFF164439),
    navBackgroundEnd: Color(0xFF0C2A23),
    navGlow: Color(0x3879DDB6),
    navForeground: Color(0xFFDDE5E0),
    navMuted: Color(0xFF8DA398),
    navSelectedForeground: _coal,
    // The selected section is the one crocus block of the menu, the same in
    // every section, with a mark of the ink in it.
    navSelectedBackground: _crocus,
    // Not used, because the theme has its own fill for the selected entry.
    navSelectedTint: 0.14,
    navSelectedBar: _ink,
    // The logo: white letters and a crocus check mark on the fir, fir letters
    // and a violet one on a sheet.
    navBrand: _white,
    navBrandTick: _crocus,
    surfaceBrand: _fir,
    surfaceBrandTick: _ink,
    navDivider: Color(0xFF2A574B),
    topBarBackground: _white,
    // The same hues on the fir of the menu: light and quiet, so that an icon
    // tells its area and the menu does not turn into a garland.
    accents: {
      AccountingArea.general: Color(0xFFA9D6C0),
      AccountingArea.money: Color(0xFFA9C8E6),
      AccountingArea.sales: Color(0xFFBFD6A2),
      AccountingArea.purchases: Color(0xFFE6C1A0),
      AccountingArea.stock: Color(0xFFD9CC96),
      AccountingArea.people: Color(0xFFC9BEEA),
      AccountingArea.taxes: Color(0xFFE3B5C8),
      AccountingArea.reporting: Color(0xFFA3D2D8),
      AccountingArea.service: Color(0xFFBCC9C2),
    },
    pageAccents: {
      AccountingArea.general: _general,
      AccountingArea.money: _money,
      AccountingArea.sales: _sales,
      AccountingArea.purchases: _purchases,
      AccountingArea.stock: _stock,
      AccountingArea.people: _people,
      AccountingArea.taxes: _taxes,
      AccountingArea.reporting: _reporting,
      AccountingArea.service: _service,
    },
    pageAccent: null,
    debit: Color(0xFF1F5C94),
    credit: Color(0xFF8A4B08),
    grandTotal: _firLight,
    deletedRowText: _hint,
    gridHeaderText: _ink2,
    gridStripe: Color(0xFFF9FBFA),
    fieldReadOnlyFill: Color(0xFFF2F5F4),
    fieldRequiredEmpty: Color(0xFFB56A00),
    fieldHint: _hint,
    focusRing: _ink,
    // Fir 22 %: the veil has the tint of the identity, not a grey one.
    coveredVeil: Color(0x3812382F),
    overlay: _white,
    tooltip: _coal,
    onTooltip: Color(0xFFF2F5F1),
    chartSeries: [_general, _money, _purchases, _people, _taxes, _stock],
    // The AI mark: a magenta, apart from the crocus of the focus; white on it
    // has a contrast of 6,6 : 1.
    aiMark: Color(0xFFA6257F),
    onAiMark: _white,
  );

  /// Big rounded corners, pills, soft shadows; striped grids without rules
  /// (`DsShape.virno`).
  static const shape = DsShape.virno;

  static const spec = DsThemeSpec(
    code: 'virno',
    label: 'virno',
    description:
        'Типова, фірмовий вигляд virno: глибоке смарагдове меню, білі '
        'аркуші з м\'якими тінями на світлому тлі, фіолетовий курсор, '
        'великі заокруглення.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
    labelAsWordmark: true,
  );
}
