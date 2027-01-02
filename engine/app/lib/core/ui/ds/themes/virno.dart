import 'package:material_ui/material_ui.dart';

import '../tokens/ds_colors.dart';
import '../tokens/ds_sections.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «virno» (`AppThemeVariant.virno`), the default theme of the program: the brand
/// book as it is (`docs/brand/`). In the list of themes its name is drawn as the
/// logo.
///
/// The side panel and the page outside the sections are light paper; the page of a
/// section lies on the colour of that section ([DsSections]); the sheets with
/// figures are white and have no outline. Letters and the one main button are ink.
/// Green is one thing only, «звірено» ([DsColors.check]); a state has its own quiet
/// ground and always stands together with its word. Every text colour pair meets AA
/// (`themes-contrast.md`).
abstract final class VirnoTheme {
  static const _paper = Color(
    0xFFF7F9F5,
  ); // the side panel, a page without a section
  static const _white = Color(0xFFFFFFFF); // a sheet
  static const _ink = Color(0xFF17201A); // letters, figures, the main button
  static const _tint = Color(
    0xFFEEF3ED,
  ); // a field and a quiet button on a sheet
  static const _line = Color(0xFFE2E8DF); // the lines of a sheet
  static const _field = Color(0xFF77826F); // the outline of a mark
  static const _muted = Color(0xFF4C564F); // text that steps back
  static const _done = Color(0xFF00A046); // the check mark
  static const _selected = Color(0xFFE6F1FF); // the current row
  static const _warnTint = Color(0xFFFFE7A3);

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _ink,
    onPrimary: _white,
    primaryContainer: _selected,
    onPrimaryContainer: _ink,
    secondary: _muted,
    onSecondary: _white,
    secondaryContainer: _tint,
    onSecondaryContainer: _ink,
    tertiary: Color(0xFF6B4300),
    onTertiary: _white,
    tertiaryContainer: _warnTint,
    onTertiaryContainer: _ink,
    error: Color(0xFF8F1414),
    onError: _white,
    errorContainer: Color(0xFFFFD9D4),
    onErrorContainer: _ink,
    surface: _white,
    onSurface: _ink,
    surfaceDim: Color(0xFFE2EAE0),
    surfaceBright: _white,
    surfaceContainerLowest: _white,
    surfaceContainerLow: _paper,
    surfaceContainer: Color(0xFFF0F5EE),
    surfaceContainerHigh: _paper,
    surfaceContainerHighest: _tint,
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
    success: Color(0xFF00552A),
    successContainer: Color(0xFFDDF5E5),
    onSuccessContainer: _ink,
    warning: Color(0xFF6B4300),
    warningContainer: _warnTint,
    onWarningContainer: _ink,
    favourite: _ink,
  );

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _paper,
    navBackground: _paper,
    navForeground: _ink,
    navMuted: _muted,
    navSelectedForeground: _ink,
    navSelectedBackground: Color(0xFFDAE6D8),
    navField: _tint,
    navBrand: _ink,
    navCheck: _done,
    navIconLight: Color(0xFFA9DB8C),
    navDivider: Color(0xFFDCE3D9),
    topBarBackground: _paper,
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
    fieldReadOnlyFill: _paper,
    fieldRequiredEmpty: Color(0xFF8A5A00),
    fieldHint: Color(0xFF59635B),
    focusRing: _ink,
    rowSelection: _selected,
    coveredVeil: Color(0x4717201A),
    overlay: _white,
    tooltip: _ink,
    onTooltip: _white,
    chartSeries: [
      _ink,
      Color(0xFF2C7FC4),
      Color(0xFF8257D6),
      Color(0xFFC93A80),
      Color(0xFFC94A3C),
      Color(0xFFA06A00),
    ],
    aiMark: _ink,
    onAiMark: _white,
  );

  /// The colours of the sections. The green of «Закриття» is the brand green: there
  /// the work is done.
  static const sections = DsSections(
    desk: DsSection(
      band: Color(0xFFDAE6D8),
      dark: Color(0xFF2C3B33),
      tint: Color(0xFFEEF4EC),
      muted: Color(0xFF4C564F),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    sales: DsSection(
      band: Color(0xFFFFB583),
      dark: Color(0xFF9A3A00),
      tint: Color(0xFFFFF1E7),
      muted: Color(0xFF444D47),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    purchases: DsSection(
      band: Color(0xFFCFB3FF),
      dark: Color(0xFF4B1B9C),
      tint: Color(0xFFF5EFFF),
      muted: Color(0xFF3F4942),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    stock: DsSection(
      band: Color(0xFFFFD05C),
      dark: Color(0xFF7A4D00),
      tint: Color(0xFFFFF6DD),
      muted: Color(0xFF4C564F),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    bank: DsSection(
      band: Color(0xFF8FCEFF),
      dark: Color(0xFF06478C),
      tint: Color(0xFFEAF5FF),
      muted: Color(0xFF444D47),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    assets: DsSection(
      band: Color(0xFFB4CEDD),
      dark: Color(0xFF1F475F),
      tint: Color(0xFFEDF4F8),
      muted: Color(0xFF465049),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    people: DsSection(
      band: Color(0xFFFFB2D3),
      dark: Color(0xFF8E1355),
      tint: Color(0xFFFFF0F6),
      muted: Color(0xFF465049),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    payroll: DsSection(
      band: Color(0xFF86E3D8),
      dark: Color(0xFF00554F),
      tint: Color(0xFFE6FAF7),
      muted: Color(0xFF4C564F),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    vat: DsSection(
      band: Color(0xFFFFA297),
      dark: Color(0xFF8F1414),
      tint: Color(0xFFFFEFED),
      muted: Color(0xFF3B453E),
      error: Color(0xFF8F1414),
      warning: Color(0xFF694200),
      success: Color(0xFF00552A),
    ),
    localTaxes: DsSection(
      band: Color(0xFFD5E26C),
      dark: Color(0xFF4A5503),
      tint: Color(0xFFF7FADF),
      muted: Color(0xFF4C564F),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    reports: DsSection(
      band: Color(0xFFB7BCFF),
      dark: Color(0xFF2A2D9E),
      tint: Color(0xFFF0F1FF),
      muted: Color(0xFF414B44),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
    closing: DsSection(
      band: Color(0xFF00A046),
      dark: Color(0xFF00552A),
      tint: Color(0xFFE3F7EA),
      muted: Color(0xFF17201A),
      error: Color(0xFF4A0A0A),
      warning: Color(0xFF311F00),
      success: Color(0xFF002A15),
    ),
    admin: DsSection(
      band: Color(0xFFC8D1C8),
      dark: Color(0xFF2E3A33),
      tint: Color(0xFFEFF3EF),
      muted: Color(0xFF4A544D),
      error: Color(0xFF8F1414),
      warning: Color(0xFF6B4300),
      success: Color(0xFF00552A),
    ),
  );

  static const shape = DsShape.virno;

  static const spec = DsThemeSpec(
    code: 'virno',
    label: 'virno',
    description:
        'Типова, фірмовий вигляд virno: світле меню, у кожного розділу свій '
        'колір, білі аркуші без рамок і зелена галочка «звірено».',
    scheme: scheme,
    tones: tones,
    colors: colors,
    sections: sections,
    shape: shape,
    labelAsWordmark: true,
  );
}
