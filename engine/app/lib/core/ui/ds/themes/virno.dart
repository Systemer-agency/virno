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
/// White sheets lie on a page of the paper of the identity; beside them stands
/// a menu of the ink. Big rounded corners, pills, soft shadows, striped grids
/// without rules. Each colour of the identity has one meaning:
///
/// - ink: the text, the buttons, the links, «Всього», the cursor of a grid, the
///   bar of the selected row, the focus, the menu;
/// - paper: the page, the head of a grid, a dialog, the selected section of the
///   menu;
/// - green: the check mark of the logo and nothing else. A green mark means
///   «checked», so no button, link or cursor is green.
///
/// The headings are in Inter Tight; the body text, the grids and the amounts
/// stay in Liberation Sans, as in every theme (`DsThemeSpec.headingFont`).
/// Every text colour pair meets AA (`themes-contrast.md`). Дт is blue and Кт is
/// brown, apart from the green of a done status and the red of an error.
abstract final class VirnoTheme {
  // The colours of the identity: ink, paper, white and the green of the check
  // mark, lighter on the ink.
  static const _ink = Color(0xFF17201A);
  static const _paper = Color(0xFFF3F6EC);
  static const _white = Color(0xFFFFFFFF);
  static const _done = Color(0xFF00A046);
  static const _doneOnInk = Color(0xFF46DB7F);

  // The lines and the quiet texts of the identity.
  static const _line = Color(0xFFCBD6BC);
  static const _haze = Color(0xFFE3E7DD);
  static const _mute = Color(0xFF535D52);
  static const _hint = Color(0xFF5F6A5D);

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _ink,
    onPrimary: _white,
    // The selected row of a grid: a deeper paper.
    primaryContainer: Color(0xFFE2EAD2),
    onPrimaryContainer: _ink,
    // Secondary (a quiet ink): totals, a neutral selection.
    secondary: _mute,
    onSecondary: _white,
    secondaryContainer: Color(0xFFE9EEDF),
    onSecondaryContainer: _ink,
    // Tertiary (blue): «pending», a warning helper text.
    tertiary: Color(0xFF2F5D8C),
    onTertiary: _white,
    tertiaryContainer: Color(0xFFDFEAF5),
    onTertiaryContainer: Color(0xFF16375A),
    error: Color(0xFF8C1D18),
    onError: _white,
    errorContainer: Color(0xFFFCE1DE),
    onErrorContainer: Color(0xFF8C1D18),
    surface: _white,
    onSurface: _ink,
    surfaceDim: _haze,
    surfaceBright: _white,
    surfaceContainerLowest: _white,
    surfaceContainerLow: _white,
    surfaceContainer: _paper,
    surfaceContainerHigh: _paper,
    surfaceContainerHighest: _haze,
    onSurfaceVariant: _mute,
    // The border of a field: 3,69 : 1 on a dialog.
    outline: Color(0xFF77826F),
    outlineVariant: _line,
    shadow: _ink,
    scrim: _ink,
    // The snack bar: ink with a paper action, as the menu.
    inverseSurface: _ink,
    onInverseSurface: _paper,
    inversePrimary: _line,
    surfaceTint: _ink,
  );

  /// A dark green «done», an ochre «attention», an old gold star. A tone stands
  /// beside its word, never alone.
  static const tones = DsTones(
    success: Color(0xFF14532D),
    successContainer: Color(0xFFDFF3E6),
    onSuccessContainer: Color(0xFF14532D),
    warning: Color(0xFF6B4300),
    warningContainer: Color(0xFFFFEFC7),
    onWarningContainer: Color(0xFF6B4300),
    favourite: Color(0xFF9A7400),
  );

  // Accents of the accounting areas on a white page (the bar under a title, the
  // series of a chart). The six hues of a chart are told apart by readers with
  // a colour vision deficiency as well.
  static const _general = Color(0xFF3D4A41);
  static const _leaf = Color(0xFF0F7A54); // the first series of a chart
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
    page: _paper,
    navBackground: _ink,
    navForeground: Color(0xFFE3E7DD),
    navMuted: Color(0xFF8E9B8C),
    navSelectedForeground: _ink,
    // The selected section is the one paper block of the menu, the same in
    // every section, with a bar of the ink along it.
    navSelectedBackground: _paper,
    // Not used, because the theme has its own fill for the selected entry.
    navSelectedTint: 0.14,
    navSelectedBar: _ink,
    // The logo: white letters on the ink, ink letters on a sheet; the check
    // mark is green on both.
    navBrand: _white,
    navBrandTick: _doneOnInk,
    surfaceBrand: _ink,
    surfaceBrandTick: _done,
    navDivider: Color(0xFF3D4A41),
    topBarBackground: _white,
    // The same hues on the ink of the menu: light and quiet, so that an icon
    // tells its area and the menu does not turn into a garland.
    accents: {
      AccountingArea.general: Color(0xFFD5DCCF),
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
    grandTotal: _ink,
    deletedRowText: _hint,
    gridHeaderText: _ink,
    gridStripe: Color(0xFFF9FAF5),
    fieldReadOnlyFill: _paper,
    fieldRequiredEmpty: Color(0xFFB56A00),
    fieldHint: _hint,
    focusRing: _ink,
    // Ink 22 %: the veil has the tint of the identity, not a grey one.
    coveredVeil: Color(0x3817201A),
    overlay: _white,
    tooltip: _ink,
    onTooltip: _paper,
    chartSeries: [_leaf, _money, _purchases, _people, _taxes, _stock],
    // The AI mark: a magenta, apart from the ink of the focus; white on it has
    // a contrast of 6,6 : 1.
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
        'Типова, фірмовий вигляд virno: темне меню, білі аркуші на '
        'світлому папері, зелена галочка в логотипі, великі заокруглення, '
        'заголовки шрифтом Inter Tight.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
    headingFont: DsFont.brand,
    labelAsWordmark: true,
  );
}
