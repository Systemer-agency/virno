import 'package:material_ui/material_ui.dart';

import '../tokens/ds_colors.dart';
import '../tokens/ds_sections.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';
import 'ds_theme_spec.dart';

/// «Контраст» (`AppThemeVariant.inkwell`): the brand book for a reader who sees
/// poorly or works in bright light. Black on white, every line and outline dark,
/// the columns of a grid ruled, the selected row and entry yellow.
abstract final class InkwellTheme {
  static const _white = Color(0xFFFFFFFF); // the page and a sheet
  static const _ink = Color(0xFF000000); // letters, figures, lines, buttons
  static const _muted = Color(0xFF2E352F); // text that steps back
  static const _line = Color(0xFF6E776C); // the lines of a sheet
  static const _done = Color(0xFF007A35); // the check mark
  static const _doneOnInk = Color(0xFF5CF096); // the check mark on ink

  /// The colour scheme, role by role.
  static const scheme = ColorScheme(
    brightness: Brightness.light,
    primary: _ink,
    onPrimary: _white,
    primaryContainer: Color(0xFFFFE58A),
    onPrimaryContainer: _ink,
    secondary: _muted,
    onSecondary: _white,
    secondaryContainer: Color(0xFFE6E9E2),
    onSecondaryContainer: _ink,
    tertiary: Color(0xFF573600),
    onTertiary: _white,
    tertiaryContainer: Color(0xFFFFEFC7),
    onTertiaryContainer: Color(0xFF6B4300),
    error: Color(0xFF8A0F0A),
    onError: _white,
    errorContainer: Color(0xFFFCE1DE),
    onErrorContainer: Color(0xFF8C1D18),
    surface: _white,
    onSurface: _ink,
    surfaceDim: Color(0xFFE6E9E2),
    surfaceBright: _white,
    surfaceContainerLowest: _white,
    surfaceContainerLow: Color(0xFFF4F6F1),
    surfaceContainer: Color(0xFFEEF0EA),
    surfaceContainerHigh: Color(0xFFF4F6F1),
    surfaceContainerHighest: Color(0xFFE6E9E2),
    onSurfaceVariant: _muted,
    outline: _ink,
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
    success: Color(0xFF0B4221),
    successContainer: Color(0xFFDFF3E6),
    onSuccessContainer: Color(0xFF0B4221),
    warning: Color(0xFF573600),
    warningContainer: Color(0xFFFFEFC7),
    onWarningContainer: Color(0xFF573600),
    favourite: _ink,
  );

  /// The roles beyond the scheme.
  static const colors = DsColors(
    page: _white,
    navBackground: _ink,
    navForeground: _white,
    navMuted: Color(0xFFD5DCD3),
    navSelectedForeground: _ink,
    navSelectedBackground: _white,
    navField: Color(0xFF2B2F2B),
    navBrand: _white,
    navCheck: _doneOnInk,
    navIconLight: Color(0xFF2F7A4C),
    navDivider: Color(0xFF7C857A),
    topBarBackground: _ink,
    check: _done,
    iconLight: Color(0xFFFFD84A),
    brandGround: Color(0xFF00A046),
    onBrandGround: _ink,
    brandGroundCheck: _white,
    debit: _ink,
    credit: Color(0xFF573600),
    grandTotal: _ink,
    deletedRowText: _muted,
    gridHeaderText: _ink,
    fieldReadOnlyFill: Color(0xFFE6E9E2),
    fieldRequiredEmpty: Color(0xFF8A5A00),
    fieldHint: Color(0xFF4A524A),
    focusRing: _ink,
    rowSelection: Color(0xFFFFE58A),
    coveredVeil: Color(0x66000000),
    overlay: _white,
    tooltip: _ink,
    onTooltip: _white,
    chartSeries: [
      _ink,
      Color(0xFFA8651B),
      Color(0xFF4E6E8E),
      Color(0xFF8A0F0A),
      Color(0xFF6E776C),
      Color(0xFF6A4C93),
    ],
    aiMark: _ink,
    onAiMark: _white,
  );

  /// One ground for every section: this theme is for those whom colours disturb.
  static const sections = DsSections.same(
    DsSection(
      band: _white,
      dark: _ink,
      tint: Color(0xFFF4F6F1),
      muted: _muted,
      error: Color(0xFF8A0F0A),
      warning: Color(0xFF573600),
      success: Color(0xFF0B4221),
    ),
  );

  static const shape = DsShape(
    radiusControl: DsRadius.control,
    radiusCard: DsRadius.card,
    radiusDialog: DsRadius.dialog,
    radiusMark: DsRadius.mark,
    gridColumnRules: true,
    outlined: true,
  );

  static const spec = DsThemeSpec(
    code: 'inkwell',
    label: 'Контраст',
    formerLabels: ['Каламар', 'Чорнильниця'],
    description:
        'Чорне на білому, темні лінії, розграфлені колонки, жовтий '
        'вибраний рядок. Для слабкого зору та яскравого світла.',
    scheme: scheme,
    tones: tones,
    colors: colors,
    sections: sections,
    shape: shape,
  );
}
