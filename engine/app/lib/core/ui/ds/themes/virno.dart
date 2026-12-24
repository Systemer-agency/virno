import 'package:material_ui/material_ui.dart';

import '../../../models/sections.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «virno» (`AppThemeVariant.virno`), the default theme of the program, follows
/// the identity of the product (`docs/brand/`): a good universal default for
/// many people, without the yellow side panel of 1С. In the list of themes its
/// name is drawn as the logo.
///
/// A deep fir menu beside a very light misty page with white bars and dialogs;
/// big rounded corners, pills, soft shadows, striped grids without rules. The
/// identity has one accent, the violet ink of the check mark in the logo, and it
/// marks one thing at a time:
///
/// - crocus, the ink on the fir: the check mark of the logo and the selected
///   section of the menu;
/// - violet, the ink on the white: the check mark of the logo, the cursor of a
///   grid, the bar of the selected row, the focus;
/// - fir: the buttons, the links, «Всього». It is lighter than the fir of the
///   menu, so that a report full of linked figures reads apart from the text.
///
/// The headings are in Inter Tight; the body text, the grids and the amounts
/// stay in Liberation Sans, as in every theme (`DsThemeSpec.headingFont`).
/// Every text colour pair meets AA (`themes-contrast.md`). Дт is blue and Кт is
/// brown, apart from the green of «done» and the red of an error.
abstract final class VirnoTheme {
  // The colours of the identity: fir, crocus, coal, white.
  static const _fir = Color(0xFF12382F);
  static const _crocus = Color(0xFFC8B6F6);
  static const _coal = Color(0xFF17201D);
  static const _white = Color(0xFFFFFFFF);

  // The fir of buttons and links, a step lighter than the menu.
  static const _firLight = Color(0xFF1B5546);

  // The violet ink on the white: the check mark of the logo and a frame that
  // reads on the selected row.
  static const _ink = Color(0xFF5A3FBF);

  // The mist of the identity, lighter where a large area lies under the sheets.
  static const _page = Color(0xFFF5F8F5);
  static const _mist = Color(0xFFECF1ED); // the head of a grid, a dialog
  static const _haze = Color(0xFFDDE4DF);
  static const _seam = Color(0xFFD9DFD9); // the soft lines
  static const _mute = Color(0xFF4F5C57);
  static const _hint = Color(0xFF5B6863);
  static const _ink2 = Color(0xFF2C3834);

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _firLight,
    onPrimary: _white,
    // The selected row of a grid: a pale crocus.
    primaryContainer: Color(0xFFEAE4FB),
    onPrimaryContainer: Color(0xFF2B1F5C),
    // Secondary (a grey fir): totals, a neutral selection.
    secondary: Color(0xFF4F665D),
    onSecondary: _white,
    secondaryContainer: Color(0xFFDFE8E2),
    onSecondaryContainer: Color(0xFF18302A),
    // Tertiary (blue): «pending», a warning helper text.
    tertiary: Color(0xFF2F5D8C),
    onTertiary: _white,
    tertiaryContainer: Color(0xFFDFEAF5),
    onTertiaryContainer: Color(0xFF16375A),
    error: Color(0xFFB3261E),
    onError: _white,
    errorContainer: Color(0xFFFBDEDA),
    onErrorContainer: Color(0xFF5E1210),
    surface: _white,
    onSurface: _coal,
    surfaceDim: _haze,
    surfaceBright: _white,
    surfaceContainerLowest: _white,
    surfaceContainerLow: _page,
    surfaceContainer: Color(0xFFF0F4F1),
    surfaceContainerHigh: _mist,
    surfaceContainerHighest: _haze,
    onSurfaceVariant: _mute,
    // The border of a field: 3,33 : 1 on a dialog.
    outline: Color(0xFF78867F),
    outlineVariant: _seam,
    shadow: _fir,
    scrim: _fir,
    // The snack bar: fir with a crocus action, as the menu.
    inverseSurface: _fir,
    onInverseSurface: Color(0xFFF2F5F1),
    inversePrimary: _crocus,
    surfaceTint: _firLight,
  );

  /// A leaf green «done», an ochre «attention», an old gold star.
  static const tones = DsTones(
    success: Color(0xFF1E7347),
    successContainer: Color(0xFFDDF1E4),
    onSuccessContainer: Color(0xFF0F3D26),
    warning: Color(0xFF8A5A00),
    warningContainer: Color(0xFFFBEBC8),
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
    navBackground: _fir,
    navForeground: Color(0xFFDDE5E0),
    navMuted: Color(0xFF8DA398),
    navSelectedForeground: _coal,
    // The selected section is the one crocus block of the menu, the same in
    // every section, with a bar of the ink along it.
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
    navDivider: Color(0xFF285045),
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
    gridStripe: Color(0xFFF7FAF8),
    fieldReadOnlyFill: Color(0xFFF2F5F1),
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
        'Типова, фірмовий вигляд virno: темно-зелене меню, світла '
        'робоча зона, фіолетовий курсор, великі заокруглення, заголовки '
        'шрифтом Inter Tight.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
    headingFont: DsFont.brand,
    labelAsWordmark: true,
  );
}
