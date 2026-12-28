import 'package:material_ui/material_ui.dart';

import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «virno» (`AppThemeVariant.virno`), the default theme of the program: the brand
/// book as it is (`docs/brand/`). In the list of themes its name is drawn as the
/// logo.
///
/// The page is warm paper, the sheets with figures are white, letters, buttons
/// and the side panel are ink. Green is one thing only, the check mark
/// «звірено» ([DsColors.check]); a state has its own quiet colours and always
/// stands together with its word. There are no shadows, gradients or see-through
/// blots. Every text colour pair meets AA (`themes-contrast.md`).
abstract final class VirnoTheme {
  static const _paper = Color(0xFFF3F6EC); // the page
  static const _white = Color(0xFFFFFFFF); // a sheet
  static const _ink = Color(
    0xFF17201A,
  ); // letters, figures, buttons, the side panel
  static const _inkLight = Color(0xFF2C3A31); // ink under the mouse
  static const _line = Color(0xFFCBD6BC); // the lines of a sheet
  static const _field = Color(0xFF77826F); // the outline of a field
  static const _muted = Color(0xFF535D52); // text that steps back
  static const _lineOnInk = Color(0xFF3D4A41);
  static const _mutedOnInk = Color(0xFFB7C3B5);
  static const _done = Color(0xFF00A046); // the check mark
  static const _doneOnInk = Color(0xFF46DB7F); // the check mark on ink

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _ink,
    onPrimary: _white,
    primaryContainer: Color(0xFFECF3DB),
    onPrimaryContainer: _ink,
    secondary: _muted,
    onSecondary: _white,
    secondaryContainer: Color(0xFFE3E7DD),
    onSecondaryContainer: _ink,
    tertiary: Color(0xFF6B4300),
    onTertiary: _white,
    tertiaryContainer: Color(0xFFFFEFC7),
    onTertiaryContainer: Color(0xFF6B4300),
    error: Color(0xFF8C1D18),
    onError: _white,
    errorContainer: Color(0xFFFCE1DE),
    onErrorContainer: Color(0xFF8C1D18),
    surface: _white,
    onSurface: _ink,
    surfaceDim: Color(0xFFE3E7DD),
    surfaceBright: _white,
    surfaceContainerLowest: _white,
    surfaceContainerLow: _paper,
    surfaceContainer: Color(0xFFEDF1E4),
    surfaceContainerHigh: _paper,
    surfaceContainerHighest: Color(0xFFE3E7DD),
    onSurfaceVariant: _muted,
    outline: _field,
    outlineVariant: _line,
    shadow: Color(0x00000000),
    scrim: _ink,
    inverseSurface: _ink,
    onInverseSurface: _white,
    inversePrimary: _white,
    surfaceTint: _ink,
  );

  /// The colours of a state; a state always stands together with its word.
  static const tones = DsTones(
    success: Color(0xFF14532D),
    successContainer: Color(0xFFDFF3E6),
    onSuccessContainer: Color(0xFF14532D),
    warning: Color(0xFF6B4300),
    warningContainer: Color(0xFFFFEFC7),
    onWarningContainer: Color(0xFF6B4300),
    favourite: _ink,
  );

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _paper,
    navBackground: _ink,
    navForeground: _white,
    navMuted: _mutedOnInk,
    navSelectedForeground: _ink,
    navSelectedBackground: _paper,
    navField: _inkLight,
    navBrand: _white,
    navCheck: _doneOnInk,
    navIconLight: Color(0xFF3F7A55),
    navDivider: _lineOnInk,
    topBarBackground: _ink,
    check: _done,
    iconLight: Color(0xFFA9DB8C),
    brandGround: _done,
    onBrandGround: _ink,
    brandGroundCheck: _white,
    debit: _ink,
    credit: _muted,
    grandTotal: _ink,
    deletedRowText: _muted,
    gridHeaderText: _muted,
    fieldReadOnlyFill: Color(0xFFE9EEDF),
    fieldRequiredEmpty: Color(0xFF8A5A00),
    fieldHint: Color(0xFF656F61),
    focusRing: _ink,
    rowSelection: Color(0xFFE3E7DD),
    coveredVeil: Color(0x4717201A),
    overlay: _white,
    tooltip: _ink,
    onTooltip: _white,
    chartSeries: [
      _ink,
      Color(0xFFA8651B),
      Color(0xFF7E93A6),
      Color(0xFF8C1D18),
      Color(0xFF87947A),
      Color(0xFF4E6E8E),
    ],
    aiMark: _ink,
    onAiMark: _white,
  );

  static const shape = DsShape.virno;

  static const spec = DsThemeSpec(
    code: 'virno',
    label: 'virno',
    description:
        'Типова, фірмовий вигляд virno: білі плитки на теплому папері, '
        'чорнило для тексту, меню й кнопок, зелена галочка «звірено» і '
        'її світло на значках.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    shape: shape,
    labelAsWordmark: true,
  );
}
