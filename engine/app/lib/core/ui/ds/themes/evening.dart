import 'package:material_ui/material_ui.dart';

import '../tokens/ds_colors.dart';
import '../tokens/ds_sections.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «Темна» (`AppThemeVariant.evening`): the brand book on ink. The sheets are ink on
/// a page a step darker, letters and buttons are the paper of the day, and the
/// check mark is the light green the book keeps for ink.
abstract final class EveningTheme {
  static const _night = Color(0xFF101612); // the page
  static const _ink = Color(0xFF17201A); // a sheet
  static const _inkLight = Color(0xFF2C3A31);
  static const _snow = Color(0xFFF3F6EC); // letters, figures, buttons
  static const _white = Color(0xFFFFFFFF);
  static const _line = Color(0xFF3D4A41); // the lines of a sheet
  static const _field = Color(0xFF8B9888); // the outline of a field
  static const _muted = Color(0xFFB7C3B5); // text that steps back
  static const _done = Color(0xFF46DB7F); // the check mark on ink

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.dark,
    primary: _snow,
    onPrimary: _ink,
    primaryContainer: Color(0xFF3D4F44),
    onPrimaryContainer: _snow,
    secondary: _muted,
    onSecondary: _ink,
    secondaryContainer: _inkLight,
    onSecondaryContainer: _snow,
    tertiary: Color(0xFFFFD27A),
    onTertiary: _ink,
    tertiaryContainer: Color(0xFF47360F),
    onTertiaryContainer: Color(0xFFFFE3A8),
    error: Color(0xFFFFB3AB),
    onError: _ink,
    errorContainer: Color(0xFF5A211C),
    onErrorContainer: Color(0xFFFFDAD5),
    surface: _ink,
    onSurface: _snow,
    surfaceDim: _night,
    surfaceBright: _inkLight,
    surfaceContainerLowest: _ink,
    surfaceContainerLow: _night,
    surfaceContainer: Color(0xFF1C2620),
    surfaceContainerHigh: Color(0xFF1C2620),
    surfaceContainerHighest: _inkLight,
    onSurfaceVariant: _muted,
    outline: _field,
    outlineVariant: _line,
    shadow: Color(0x00000000),
    scrim: Color(0xFF050806),
    inverseSurface: _snow,
    onInverseSurface: _ink,
    inversePrimary: _ink,
    surfaceTint: _snow,
  );

  /// The colours of a state; a state always stands together with its word.
  static const tones = DsTones(
    success: Color(0xFF8FE3B0),
    successContainer: Color(0xFF1D4630),
    onSuccessContainer: Color(0xFFC9F5DA),
    warning: Color(0xFFFFD27A),
    warningContainer: Color(0xFF47360F),
    onWarningContainer: Color(0xFFFFE3A8),
    favourite: _snow,
  );

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _night,
    navBackground: _night,
    navForeground: _snow,
    navMuted: _muted,
    navSelectedForeground: _snow,
    navSelectedBackground: Color(0xFF243029),
    navField: _inkLight,
    navBrand: _white,
    navCheck: _done,
    navIconLight: Color(0xFF3F7A55),
    navDivider: _line,
    topBarBackground: _night,
    check: _done,
    iconLight: Color(0xFF3F7A55),
    brandGround: Color(0xFF00A046),
    onBrandGround: _ink,
    brandGroundCheck: _white,
    debit: _snow,
    credit: _muted,
    grandTotal: _snow,
    deletedRowText: Color(0xFF9AA697),
    gridHeaderText: _muted,
    fieldReadOnlyFill: Color(0xFF222D26),
    fieldRequiredEmpty: Color(0xFFFFD27A),
    fieldHint: Color(0xFF9AA697),
    focusRing: _snow,
    rowSelection: Color(0xFF3D4F44),
    coveredVeil: Color(0x66050806),
    overlay: Color(0xFF1C2620),
    tooltip: _snow,
    onTooltip: _ink,
    chartSeries: [
      _snow,
      Color(0xFFE2A45E),
      Color(0xFF8FB0CC),
      Color(0xFFFF9C92),
      Color(0xFF9DAA8E),
      Color(0xFFC3A3D8),
    ],
    aiMark: _snow,
    onAiMark: _ink,
  );

  /// The colours of the sections after dark: the same ones, deep and quiet.
  static const sections = DsSections(
    desk: DsSection(
      band: Color(0xFF243029),
      dark: Color(0xFFDAE6D8),
      tint: Color(0xFF232F28),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    sales: DsSection(
      band: Color(0xFF4A250A),
      dark: Color(0xFFFFB583),
      tint: Color(0xFF5F2E0C),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    purchases: DsSection(
      band: Color(0xFF29184C),
      dark: Color(0xFFCFB3FF),
      tint: Color(0xFF341D62),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    stock: DsSection(
      band: Color(0xFF3D2D0A),
      dark: Color(0xFFFFD05C),
      tint: Color(0xFF4D390C),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    bank: DsSection(
      band: Color(0xFF0C2B45),
      dark: Color(0xFF8FCEFF),
      tint: Color(0xFF0E3559),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    assets: DsSection(
      band: Color(0xFF162B32),
      dark: Color(0xFFB4CEDD),
      tint: Color(0xFF1B3540),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    people: DsSection(
      band: Color(0xFF45152E),
      dark: Color(0xFFFFB2D3),
      tint: Color(0xFF58193A),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    payroll: DsSection(
      band: Color(0xFF09302C),
      dark: Color(0xFF86E3D8),
      tint: Color(0xFF0A3D37),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    vat: DsSection(
      band: Color(0xFF451513),
      dark: Color(0xFFFFA297),
      tint: Color(0xFF591917),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    localTaxes: DsSection(
      band: Color(0xFF28300C),
      dark: Color(0xFFD5E26C),
      tint: Color(0xFF333D0D),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    reports: DsSection(
      band: Color(0xFF1B204D),
      dark: Color(0xFFB7BCFF),
      tint: Color(0xFF212763),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    closing: DsSection(
      band: Color(0xFF09301C),
      dark: Color(0xFF46DB7F),
      tint: Color(0xFF0A3D23),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
    admin: DsSection(
      band: Color(0xFF252F29),
      dark: Color(0xFFC8D1C8),
      tint: Color(0xFF242E28),
      muted: Color(0xFFB7C3B5),
      error: Color(0xFFFFB3AB),
      warning: Color(0xFFFFD27A),
      success: Color(0xFF8FE3B0),
    ),
  );

  static const shape = DsShape.virno;

  static const spec = DsThemeSpec(
    code: 'evening',
    label: 'Темна',
    formerLabels: ['Вечірня', 'Вечорниці'],
    description:
        'Той самий вигляд на чорнилі: темні аркуші, світлі літери й '
        'кнопки, ясно-зелена галочка. Для роботи ввечері.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    sections: sections,
    shape: shape,
  );
}
