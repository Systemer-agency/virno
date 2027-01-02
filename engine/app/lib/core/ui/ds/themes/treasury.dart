import 'package:material_ui/material_ui.dart';

import '../tokens/ds_colors.dart';
import '../tokens/ds_sections.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «Біла» (`AppThemeVariant.treasury`): the brand book without the paper. The page
/// is as white as the sheets on it and the side panel is light, for a bright
/// office and for printing the screen.
abstract final class TreasuryTheme {
  static const _paper = Color(0xFFF7F8F6); // a tint for the head of a grid
  static const _white = Color(0xFFFFFFFF); // a sheet
  static const _ink = Color(
    0xFF17201A,
  ); // letters, figures, buttons, the side panel
  static const _line = Color(0xFFD3D8CF); // the lines of a sheet
  static const _field = Color(0xFF77826F); // the outline of a field
  static const _muted = Color(0xFF535D52); // text that steps back
  static const _done = Color(0xFF00A046); // the check mark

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
    page: _white,
    navBackground: Color(0xFFEEF1EA),
    navForeground: _ink,
    navMuted: _muted,
    navSelectedForeground: _ink,
    navSelectedBackground: _white,
    navField: _white,
    navBrand: _ink,
    navCheck: _done,
    navIconLight: Color(0xFFA9DB8C),
    navDivider: Color(0xFFD3D8CF),
    topBarBackground: Color(0xFFEEF1EA),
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
    fieldReadOnlyFill: Color(0xFFF1F3EE),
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

  /// One ground for every section: this theme is for those whom colours disturb.
  static const sections = DsSections.same(
    DsSection(
      band: _white,
      dark: _ink,
      tint: _paper,
      muted: _muted,
      error: Color(0xFF8C1D18),
      warning: Color(0xFF6B4300),
      success: Color(0xFF14532D),
    ),
  );

  static const shape = DsShape.lined;

  static const spec = DsThemeSpec(
    code: 'treasury',
    label: 'Біла',
    formerLabels: ['Скарбниця'],
    description:
        'Білий екран без кольору паперу й світла бічна панель. Для '
        'світлого кабінету та проєктора.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    sections: sections,
    shape: shape,
  );
}
