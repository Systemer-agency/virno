import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../ui/ds/ds.dart';
import '../ui/page_transition/page_transition.dart';
import 'theme_variant.dart';

export 'theme_variant.dart' show AppThemeVariant;

/// The `ThemeData` the application is drawn with: that of the chosen theme
/// ([themeVariantProvider]) and density of tables ([tableDensityProvider]). A layout test substitutes its own theme here
/// (`theme_layout_test.dart`).
final appThemeProvider = Provider<ThemeData>(
  (ref) => AppTheme.of(
    ref.watch(themeVariantProvider),
    ref.watch(tableDensityProvider),
  ),
);

/// Dense, data-first Material 3 theme for an accounting workstation, built
/// from the design tokens (`core/ui/ds/tokens/ds_tokens.dart`).
abstract final class AppTheme {
  /// The font of the interface in every theme ([DsFont.text]).
  static const fontFamily = DsFont.text;

  /// The theme of [variant]; the default one ([AppThemeVariant.byDefault]),
  /// with tables of [density].
  static ThemeData of([
    AppThemeVariant variant = AppThemeVariant.byDefault,
    DsDensity density = DsDensity.byDefault,
  ]) => build(variant.spec, density);

  /// The `ThemeData` of the theme [spec]: every colour and radius comes from
  /// [spec]; sizes, paddings, lines and the font are tokens shared by all themes.
  static ThemeData build(
    DsThemeSpec spec, [
    DsDensity density = DsDensity.byDefault,
  ]) {
    final scheme = spec.scheme;
    final colors = spec.colors;
    final shape = spec.shape;
    final base = ThemeData(
      useMaterial3: true,
      // Bundled font with Cyrillic (pubspec.yaml): no CDN fonts needed.
      fontFamily: fontFamily,
      fontFamilyFallback: const [DsFont.fallback],
      colorScheme: scheme,
      brightness: scheme.brightness,
      // No layer has a shadow: an outline of ink stands in for it.
      shadowColor: scheme.shadow,
      visualDensity: VisualDensity.compact,
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
      // Hover and press feedback is minimal (DsHover): no Material ripple
      // anywhere, a press changes the fill immediately, and the hover fill of
      // an InkWell is barely visible. What has the keyboard is filled as the
      // selected row of a grid.
      focusColor: scheme.primaryContainer,
      splashFactory: NoSplash.splashFactory,
      splashColor: Colors.transparent,
      hoverColor: scheme.onSurface.withValues(alpha: DsHover.opacity),
      highlightColor: scheme.onSurface.withValues(
        alpha: DsHover.pressedOpacity,
      ),
    );
    final text = _untracked(
      base.textTheme.apply(
        bodyColor: scheme.onSurface,
        displayColor: scheme.onSurface,
      ),
    );
    final textTheme = text.copyWith(
      // Material 3 uses bodyLarge for TextField input, inline hints and
      // DropdownMenu, so it is set to the design system's field text, and typed
      // and displayed values look alike everywhere.
      bodyLarge: text.bodyLarge?.merge(DsFieldStyle.text),
      bodyMedium: text.bodyMedium?.copyWith(fontSize: DsFontSize.body),
      bodySmall: text.bodySmall?.copyWith(fontSize: DsFontSize.caption),
      labelLarge: text.labelLarge?.copyWith(fontSize: DsFontSize.body),
      // Block, page and dialog titles.
      titleMedium: text.titleMedium?.copyWith(fontSize: DsFontSize.title),
      titleLarge: _display(text.titleLarge, DsFontSize.headline),
      headlineSmall: _display(text.headlineSmall, DsFontSize.headline),
    );
    return base.copyWith(
      textTheme: textTheme,
      extensions: [colors, spec.tones, spec.sections, shape, density.grid],
      // White sheets lie on the page background.
      scaffoldBackgroundColor: colors.page,
      // The same page transition on every platform: an object's page is
      // uncovered from left to right, opaque, so nothing shows through it.
      pageTransitionsTheme: PageWipeTransitionsBuilder.theme,
      dividerTheme: DividerThemeData(
        color: scheme.outlineVariant,
        space: 1,
        thickness: 1,
      ),
      inputDecorationTheme: DsFieldStyle.theme(scheme, colors, shape),
      // A card is a tile of the page: white, with eased corners and an even line
      // around it.
      cardTheme: CardThemeData(
        color: scheme.surface,
        elevation: 0,
        margin: EdgeInsets.zero,
        shape: shape.tile(scheme),
      ),
      // Buttons («Кнопки»): one height (DsSize.button, the height of a field)
      // for filled, outlined, text, icon and segmented buttons, so a toolbar
      // forms one even line, and one icon size (DsSize.iconMd); screens never
      // size a button icon.
      filledButtonTheme: FilledButtonThemeData(
        style: DsButtonStyle.filled(scheme).merge(
          DsButtonStyle.base(
            padding: DsButtonStyle.padding,
            radius: shape.radiusControl,
          ),
        ),
      ),
      // Outlined, text and icon buttons get the light DsHover fill on hover
      // (Material's 8 % is stronger). A filled button keeps Material's, because
      // its tonal variant has content of a different colour than the filled
      // one.
      outlinedButtonTheme: _quiet(
        scheme,
        colors,
        shape,
        scheme.secondaryContainer,
      ),
      textButtonTheme: TextButtonThemeData(
        style: DsButtonStyle.text(scheme, colors).merge(
          DsButtonStyle.base(
            padding: DsButtonStyle.textPadding,
            radius: shape.radiusControl,
          ),
        ),
      ),
      iconButtonTheme: IconButtonThemeData(
        style: DsButtonStyle.icon.copyWith(
          overlayColor: DsHover.overlay(scheme.onSurfaceVariant),
          shape: WidgetStatePropertyAll(
            RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(shape.radiusControl),
            ),
          ),
        ),
      ),
      // SegmentedButton ignores minimumSize: its height is 40 px plus the
      // density, so «compact» (−8) is what brings it to DsSize.button.
      segmentedButtonTheme: _segments(text, scheme, shape),
      // A menu that opens under a button (the theme list of the top bar,
      // `⋮`, the user menu): the corners of a card of the theme.
      popupMenuTheme: PopupMenuThemeData(
        color: colors.overlay,
        elevation: shape.overlayElevation,
        shadowColor: shape.overlayShadowColor(scheme),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(shape.radiusControl),
          side: shape.overlaySide(scheme),
        ),
      ),
      menuButtonTheme: const MenuButtonThemeData(
        style: ButtonStyle(iconSize: WidgetStatePropertyAll(DsSize.iconMd)),
      ),
      // Chips keep Material's geometry; only the text (the button text of
      // the system) and the control radius are the design system's.
      chipTheme: ChipThemeData(
        labelStyle: text.labelLarge?.copyWith(fontSize: DsFontSize.body),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(shape.radiusControl),
        ),
      ),
      dialogTheme: DialogThemeData(
        // The layer over the page; Material's own dialog has the grey of a
        // grid header.
        backgroundColor: colors.overlay,
        barrierColor: scheme.scrim.withValues(alpha: DsOpacity.dialogScrim),
        titleTextStyle: text.titleMedium?.copyWith(
          fontSize: DsFontSize.title,
          fontWeight: DsFontWeight.heading,
        ),
        elevation: 0,
        contentTextStyle: text.bodyMedium?.copyWith(fontSize: DsFontSize.body),
        actionsPadding: const EdgeInsets.fromLTRB(
          DsSpace.xxl,
          0,
          DsSpace.xxl,
          DsSpace.xl,
        ),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(shape.radiusDialog),
          side: shape.overlaySide(scheme),
        ),
      ),
      tooltipTheme: TooltipThemeData(
        waitDuration: DsDuration.tooltipWait,
        constraints: const BoxConstraints(maxWidth: DsSize.tooltipMaxWidth),
        decoration: BoxDecoration(
          color: colors.tooltip,
          borderRadius: BorderRadius.circular(shape.radiusMark),
        ),
        // Material's own tooltip text (the body text of the localized theme at
        // the platform size, `Tooltip`), in the colour of the theme: Material's
        // default is white on a light theme and black on a dark one.
        textStyle: base.typography.englishLike.bodyMedium
            ?.merge(textTheme.bodyMedium)
            .copyWith(
              color: colors.onTooltip,
              fontSize: _tooltipFontSize(base.platform),
            ),
      ),
      tabBarTheme: TabBarThemeData(
        labelStyle: text.labelLarge?.copyWith(
          fontSize: DsFontSize.body,
          fontWeight: DsFontWeight.strong,
        ),
        unselectedLabelStyle: text.labelLarge?.copyWith(
          fontSize: DsFontSize.body,
        ),
        tabAlignment: TabAlignment.start,
        // A tab that is not current uses the muted surface text colour; on
        // hover it darkens slightly to the surface text colour (`AppTabBar`),
        // which the current tab has in bold.
        unselectedLabelColor: scheme.onSurfaceVariant,
        // No ink on tabs on hover or press: a tab that is not current gets a
        // light fill and a darker label from the strip (`AppTabBar`,
        // DsHover.opacity), and the current tab does not change. The strip
        // draws its own focus (the tinted current tab) instead of tab ink.
        overlayColor: DsHover.none,
        splashFactory: NoSplash.splashFactory,
      ),
      // Checkboxes, radio buttons and switches: no hover circle and no press
      // ripple, only the hand cursor. The keyboard focus circle stays
      // Material's (`null` is the default).
      checkboxTheme: CheckboxThemeData(overlayColor: DsHover.none),
      radioTheme: RadioThemeData(overlayColor: DsHover.none),
      switchTheme: SwitchThemeData(overlayColor: DsHover.none),
      // A scrollbar is a thin even thumb that darkens under the mouse; the
      // width of its track stays Material's (the gutter of a grid).
      scrollbarTheme: ScrollbarThemeData(
        radius: const Radius.circular(DsRadius.bar),
        thumbColor: WidgetStateProperty.resolveWith(
          (states) => scheme.onSurface.withValues(
            alpha: states.contains(WidgetState.dragged)
                ? 0.46
                : states.contains(WidgetState.hovered)
                ? 0.36
                : 0.20,
          ),
        ),
      ),
      listTileTheme: const ListTileThemeData(
        dense: true,
        visualDensity: VisualDensity.compact,
      ),
      snackBarTheme: SnackBarThemeData(
        behavior: SnackBarBehavior.floating,
        width: 520,
        elevation: 0,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(shape.radiusControl),
        ),
      ),
    );
  }

  /// [theme] without the tracking of Material (the font is spaced for the screen
  /// as it is, and wider letters cost a dense table its columns) and in the three
  /// weights of the brand book: headings are bold, labels semibold, text regular.
  static TextTheme _untracked(TextTheme theme) {
    TextStyle? of(TextStyle? style, FontWeight weight) =>
        style?.copyWith(letterSpacing: 0, fontWeight: weight);
    TextStyle? heading(TextStyle? style) => of(style, DsFontWeight.heading);
    TextStyle? label(TextStyle? style) => of(style, DsFontWeight.strong);
    TextStyle? body(TextStyle? style) => of(style, DsFontWeight.regular);
    return TextTheme(
      displayLarge: heading(theme.displayLarge),
      displayMedium: heading(theme.displayMedium),
      displaySmall: heading(theme.displaySmall),
      headlineLarge: heading(theme.headlineLarge),
      headlineMedium: heading(theme.headlineMedium),
      headlineSmall: heading(theme.headlineSmall),
      titleLarge: heading(theme.titleLarge),
      titleMedium: heading(theme.titleMedium),
      titleSmall: label(theme.titleSmall),
      bodyLarge: body(theme.bodyLarge),
      bodyMedium: body(theme.bodyMedium),
      bodySmall: body(theme.bodySmall),
      labelLarge: label(theme.labelLarge),
      labelMedium: label(theme.labelMedium),
      labelSmall: label(theme.labelSmall),
    );
  }

  /// The size of Material's tooltip text on [platform] (`Tooltip`): 12 on
  /// a desktop, 14 elsewhere.
  static double _tooltipFontSize(TargetPlatform platform) => switch (platform) {
    TargetPlatform.macOS ||
    TargetPlatform.linux ||
    TargetPlatform.windows => DsFontSize.caption,
    _ => 14,
  };

  /// The quiet button: [fill] tells it from what it lies on.
  static OutlinedButtonThemeData _quiet(
    ColorScheme scheme,
    DsColors colors,
    DsShape shape,
    Color fill,
  ) => OutlinedButtonThemeData(
    style:
        DsButtonStyle.outlined(
          scheme,
          colors,
          fill: shape.outlined ? scheme.surface : fill,
          outlined: shape.outlined,
        ).merge(
          DsButtonStyle.base(
            padding: DsButtonStyle.padding,
            radius: shape.radiusControl,
          ),
        ),
  );

  /// A choice of a few in one line, the chosen one ink.
  static SegmentedButtonThemeData _segments(
    TextTheme text,
    ColorScheme scheme,
    DsShape shape,
  ) => SegmentedButtonThemeData(
    style: ButtonStyle(
      iconSize: const WidgetStatePropertyAll(DsSize.iconMd),
      padding: const WidgetStatePropertyAll(EdgeInsets.zero),
      visualDensity: const VisualDensity(
        horizontal: 0,
        vertical: (DsSize.button - 40) / 4,
      ),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      overlayColor: DsHover.overlay(scheme.onSurface),
      textStyle: WidgetStatePropertyAll(
        text.labelLarge?.copyWith(fontSize: DsFontSize.body),
      ),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(shape.radiusControl),
        ),
      ),
      // `AppSegmented` draws the track and the tile of the chosen one.
      side: const WidgetStatePropertyAll(BorderSide.none),
      backgroundColor: const WidgetStatePropertyAll(Colors.transparent),
      foregroundColor: WidgetStateProperty.resolveWith(
        (states) =>
            states.contains(WidgetState.disabled) ? null : scheme.onSurface,
      ),
    ),
  );

  /// The theme of a page that lies on the colour of [section]: [sheet] is the
  /// theme of the white sheets on it, which [DsSheetGround] brings back. A field
  /// and a quiet button are white here, and text that steps back, a refusal and a
  /// warning are as dark as the colour needs.
  static ThemeData ground(ThemeData sheet, DsSectionKind section) {
    final sections = sheet.extension<DsSections>();
    final own = sheet.extension<DsColors>();
    if (sections == null || own == null) return sheet;
    final known = _knownSheet(sheet);
    return (_grounds[known] ??= {})[section] ??= _ground(
      known,
      sections.of(section),
      own,
    );
  }

  static final _grounds = Expando<Map<DsSectionKind, ThemeData>>();

  /// [sheet], or the one a ground was made for before if they are equal.
  /// `Theme.of` gives a localized copy of the theme and remembers only the last
  /// few copies; with another ground the page would be built anew whenever the
  /// shell around it is.
  static ThemeData _knownSheet(ThemeData sheet) {
    final last = _lastSheet;
    if (last != null && (identical(last, sheet) || last == sheet)) return last;
    return _lastSheet = sheet;
  }

  static ThemeData? _lastSheet;

  static ThemeData _ground(ThemeData sheet, DsSection look, DsColors own) {
    final shape = DsShape.ofTheme(sheet);
    final white = sheet.colorScheme.surface;
    final quiet = Color.alphaBlend(
      white.withValues(alpha: DsOpacity.onGround),
      look.band,
    );
    final scheme = sheet.colorScheme.copyWith(
      onSurfaceVariant: look.muted,
      error: look.error,
      tertiary: look.warning,
      outlineVariant: shape.outlined
          ? null
          : Color.alphaBlend(
              look.muted.withValues(alpha: DsOpacity.lineOnGround),
              look.band,
            ),
      secondaryContainer: shape.outlined ? null : quiet,
      surfaceContainerHighest: shape.outlined ? null : quiet,
    );
    final tones = (sheet.extension<DsTones>() ?? DsThemes.virno.tones).copyWith(
      success: look.success,
      warning: look.warning,
    );
    final colors = own.copyWith(
      page: look.band,
      // The green check mark turns white on the green page of «Закриття».
      check: look.band == own.check ? white : null,
      iconLight: shape.outlined ? null : white,
    );
    final ground = sheet.copyWith(
      colorScheme: scheme,
      scaffoldBackgroundColor: look.band,
      extensions: [
        for (final e in sheet.extensions.values)
          switch (e) {
            DsColors() => colors,
            DsTones() => tones,
            _ => e,
          },
        DsGround(sheet: sheet, section: look),
      ],
      dividerTheme: sheet.dividerTheme.copyWith(color: scheme.outlineVariant),
      inputDecorationTheme: DsFieldStyle.theme(
        scheme,
        colors,
        shape,
        fill: white,
      ),
      outlinedButtonTheme: _quiet(scheme, colors, shape, quiet),
      segmentedButtonTheme: _segments(sheet.textTheme, scheme, shape),
      tabBarTheme: sheet.tabBarTheme.copyWith(
        unselectedLabelColor: scheme.onSurfaceVariant,
      ),
    );
    DsTones.keep(ground.colorScheme, tones);
    return ground;
  }

  /// The theme of what lies on the green of a work that is done: ink for every
  /// word, a tile of white glass, the check mark in white. [sheet] is the theme
  /// of the white sheets around it.
  static ThemeData done(ThemeData sheet) {
    final own = sheet.extension<DsColors>();
    if (own == null) return sheet;
    return _dones[sheet] ??= _done(sheet, own);
  }

  static final _dones = Expando<ThemeData>();

  static ThemeData _done(ThemeData sheet, DsColors own) {
    final ground = own.brandGround;
    final ink = own.onBrandGround;
    final glass = Color.alphaBlend(
      own.brandGroundCheck.withValues(alpha: DsOpacity.glassOnDone),
      ground,
    );
    final scheme = sheet.colorScheme.copyWith(
      onSurface: ink,
      onSurfaceVariant: ink,
      error: ink,
      tertiary: ink,
      // The chosen tile is white.
      primaryContainer: own.brandGroundCheck,
      onPrimaryContainer: ink,
      secondaryContainer: glass,
      surfaceContainerLow: glass,
      outlineVariant: Color.alphaBlend(
        ink.withValues(alpha: DsOpacity.lineOnGround),
        ground,
      ),
    );
    final tones = (sheet.extension<DsTones>() ?? DsThemes.virno.tones).copyWith(
      success: ink,
      warning: ink,
    );
    final colors = own.copyWith(check: own.brandGroundCheck, focusRing: ink);
    final done = sheet.copyWith(
      colorScheme: scheme,
      textTheme: sheet.textTheme.apply(bodyColor: ink, displayColor: ink),
      iconTheme: sheet.iconTheme.copyWith(color: ink),
      extensions: [
        for (final e in sheet.extensions.values)
          switch (e) {
            DsColors() => colors,
            DsTones() => tones,
            _ => e,
          },
      ],
      textButtonTheme: TextButtonThemeData(
        style: DsButtonStyle.text(
          scheme,
          colors,
        ).merge(sheet.textButtonTheme.style),
      ),
    );
    DsTones.keep(done.colorScheme, tones);
    return done;
  }

  /// A page title and a large amount: the display font, its letters close.
  static TextStyle? _display(TextStyle? style, double size) => style?.copyWith(
    fontFamily: DsFont.display,
    fontFamilyFallback: const [DsFont.text, DsFont.fallback],
    fontSize: size,
    letterSpacing: size * DsFont.tight,
  );

  /// Tabular figures for numeric columns ([DsFont.tabularFigures]).
  static const tabularFigures = DsFont.tabularFigures;
}

/// Colors with accounting meaning that are not part of the M3 scheme. The
/// semantic colours are [StatusTone]s (`ds_tone.dart`, including the star of a
/// favourite report); these names remain for the places that talk about
/// documents.
extension AccountingColors on ColorScheme {
  Color get posted => toneColor(StatusTone.success);
  Color get draft => toneColor(StatusTone.neutral);
  Color get warning => toneColor(StatusTone.warning);

  Color get gridHeader => surfaceContainerHigh;
}
