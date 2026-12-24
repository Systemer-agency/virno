import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../ui/ds/ds.dart';
import '../ui/page_transition/page_transition.dart';
import 'theme_variant.dart';

export 'theme_variant.dart' show AppThemeVariant;

/// The `ThemeData` the application is drawn with: that of the chosen theme
/// ([themeVariantProvider]). A layout test substitutes its own theme here
/// (`theme_layout_test.dart`).
final appThemeProvider = Provider<ThemeData>(
  (ref) => AppTheme.of(ref.watch(themeVariantProvider)),
);

/// Dense, data-first Material 3 theme for an accounting workstation, built
/// from the design tokens (`core/ui/ds/tokens/ds_tokens.dart`).
abstract final class AppTheme {
  /// Row height used by all dense grids (lists, document tables, reports).
  static const rowHeight = DsSize.gridRow;
  static const headerHeight = DsSize.gridHeader;

  /// The font of the interface in every theme ([DsFont.text]).
  static const fontFamily = DsFont.text;

  /// The theme of [variant]; the default one ([AppThemeVariant.byDefault]).
  static ThemeData of([AppThemeVariant variant = AppThemeVariant.byDefault]) =>
      build(variant.spec);

  /// The `ThemeData` of the theme [spec]: every colour, radius, shadow and
  /// heading weight comes from [spec]; sizes, paddings and the font are tokens
  /// shared by all themes.
  static ThemeData build(DsThemeSpec spec) {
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
      visualDensity: VisualDensity.compact,
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
      // Hover and press feedback is minimal (DsHover): no Material ripple
      // anywhere, a press changes the fill immediately, and the hover fill of
      // an InkWell is barely visible. The focus colour stays Material's.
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
      // Section, page and dialog titles: the weight of the theme, the
      // strong one or a thinner one (DsShape.headingWeight).
      titleMedium: text.titleMedium?.copyWith(
        fontSize: DsFontSize.title,
        fontWeight: shape.headingWeight,
      ),
      titleLarge: text.titleLarge?.copyWith(
        fontSize: DsFontSize.headline,
        fontWeight: shape.headingWeight,
        letterSpacing: DsFont.tight,
      ),
    );
    return base.copyWith(
      textTheme: textTheme,
      extensions: [colors, spec.tones, shape],
      // White cards and the title bar sit on the page background.
      scaffoldBackgroundColor: colors.page,
      // The same page transition on every platform: an object's page slides in
      // opaque, so nothing shows through it.
      pageTransitionsTheme: PageSlideTransitionsBuilder.theme,
      dividerTheme: DividerThemeData(
        color: scheme.outlineVariant,
        space: 1,
        thickness: 1,
      ),
      inputDecorationTheme: DsFieldStyle.theme(scheme, colors, shape),
      // A card is a sheet: the surface colour, a hairline and, in a theme with
      // shadows, a hint of a shadow. Material's own card has the colour of the
      // page (surfaceContainerLow) and would melt into it.
      cardTheme: CardThemeData(
        color: scheme.surface,
        elevation: shape.elevationSurface,
        margin: EdgeInsets.zero,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(shape.radiusCard),
          side: BorderSide(color: scheme.outlineVariant),
        ),
      ),
      // Buttons («Кнопки»): one height (DsSize.button, the height of a field)
      // for filled, outlined, text, icon and segmented buttons, so a toolbar
      // forms one even line, and one icon size (DsSize.iconMd); screens never
      // size a button icon.
      filledButtonTheme: FilledButtonThemeData(
        style:
            DsButtonStyle.base(
              padding: DsButtonStyle.padding,
              radius: shape.radiusControl,
            ).copyWith(
              elevation: DsButtonStyle.lift(raised: shape.elevationSurface > 0),
              backgroundBuilder: DsButtonStyle.sheen(shape.buttonSheen),
              textStyle: WidgetStatePropertyAll(
                text.labelLarge?.copyWith(
                  fontSize: DsFontSize.body,
                  fontWeight: DsFontWeight.strong,
                ),
              ),
            ),
      ),
      // Outlined, text and icon buttons get the light DsHover fill on hover
      // (Material's 8 % is stronger). A filled button keeps Material's, because
      // its tonal variant has content of a different colour than the filled
      // one.
      outlinedButtonTheme: OutlinedButtonThemeData(
        style: DsButtonStyle.outlined(scheme).merge(
          DsButtonStyle.base(
            padding: DsButtonStyle.padding,
            radius: shape.radiusControl,
          ),
        ),
      ),
      textButtonTheme: TextButtonThemeData(
        style: DsButtonStyle.base(
          padding: DsButtonStyle.textPadding,
          radius: shape.radiusControl,
        ).copyWith(overlayColor: DsHover.overlay(scheme.primary)),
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
      segmentedButtonTheme: SegmentedButtonThemeData(
        style: ButtonStyle(
          iconSize: const WidgetStatePropertyAll(DsSize.iconMd),
          padding: const WidgetStatePropertyAll(DsButtonStyle.padding),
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
          side: WidgetStatePropertyAll(
            BorderSide(color: DsButtonStyle.hairline(scheme)),
          ),
          // The chosen segment in the accent, not the pale secondary
          // container.
          backgroundColor: WidgetStateProperty.resolveWith(
            (states) => states.contains(WidgetState.selected)
                ? scheme.primaryContainer
                : states.contains(WidgetState.disabled)
                ? null
                : scheme.surface,
          ),
          foregroundColor: WidgetStateProperty.resolveWith(
            (states) => states.contains(WidgetState.disabled)
                ? null
                : states.contains(WidgetState.selected)
                ? scheme.onPrimaryContainer
                : scheme.onSurface,
          ),
        ),
      ),
      // A menu that opens under a button (the theme list of the top bar,
      // `⋮`, the user menu): the corners of a card of the theme.
      popupMenuTheme: PopupMenuThemeData(
        color: colors.overlay,
        elevation: shape.elevationMenu,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(shape.radiusCard),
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
          fontWeight: shape.headingWeight,
        ),
        elevation: shape.elevationDialog,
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
          borderRadius: BorderRadius.circular(shape.radiusTooltip),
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
      // A scrollbar is a thin rounded thumb that darkens under the mouse; the
      // width of its track stays Material's (the gutter of a grid).
      scrollbarTheme: ScrollbarThemeData(
        radius: const Radius.circular(DsRadius.control),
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
      snackBarTheme: const SnackBarThemeData(
        behavior: SnackBarBehavior.floating,
        width: 520,
      ),
    );
  }

  /// [theme] without the tracking of Material: Inter Tight is spaced for the
  /// screen as it is, and wider letters cost a dense table its columns.
  static TextTheme _untracked(TextTheme theme) {
    TextStyle? flat(TextStyle? style) => style?.copyWith(letterSpacing: 0);
    return TextTheme(
      displayLarge: flat(theme.displayLarge),
      displayMedium: flat(theme.displayMedium),
      displaySmall: flat(theme.displaySmall),
      headlineLarge: flat(theme.headlineLarge),
      headlineMedium: flat(theme.headlineMedium),
      headlineSmall: flat(theme.headlineSmall),
      titleLarge: flat(theme.titleLarge),
      titleMedium: flat(theme.titleMedium),
      titleSmall: flat(theme.titleSmall),
      bodyLarge: flat(theme.bodyLarge),
      bodyMedium: flat(theme.bodyMedium),
      bodySmall: flat(theme.bodySmall),
      labelLarge: flat(theme.labelLarge),
      labelMedium: flat(theme.labelMedium),
      labelSmall: flat(theme.labelSmall),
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
  Color get gridStripe => surfaceContainerLow;
  Color get gridSelection => primaryContainer;
}
