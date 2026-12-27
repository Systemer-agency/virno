// The color theme of the client («Теми й кольорові ролі»): «virno» is the
// default; its key colors, tones and form are a recorded snapshot of the brand
// book. The contract of every theme
// (completeness, contrast, layout) is in theme_contract_test.dart,
// theme_contrast_test.dart and theme_layout_test.dart.
import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

/// Relative luminance of [c] (WCAG 2.1).
double _luminance(Color c) {
  double channel(double v) =>
      v <= 0.03928 ? v / 12.92 : math.pow((v + 0.055) / 1.055, 2.4).toDouble();
  return 0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b);
}

/// Contrast ratio of [a] and [b], 1…21.
double _contrast(Color a, Color b) {
  final la = _luminance(a);
  final lb = _luminance(b);
  return (math.max(la, lb) + 0.05) / (math.min(la, lb) + 0.05);
}

Matcher _contrastAtLeast(double min, Color background) => predicate<Color>(
  (c) => _contrast(c, background) >= min,
  'contrast ≥ $min to $background',
);

void main() {
  group('«virno» is the default and does not change', () {
    // Recorded when «virno» became the default and «Сучасна» and «Затишна»
    // were removed: a change here changes what users see, and is made on
    // purpose.
    test('the colour scheme', () {
      final s = AppTheme.of().colorScheme;
      expect(s, DsThemes.virno.scheme);
      expect(s.brightness, Brightness.light);
      // Buttons, letters and the selection are ink, never green.
      expect(s.primary, const Color(0xFF17201A));
      expect(s.onPrimary, const Color(0xFFFFFFFF));
      expect(s.primaryContainer, const Color(0xFFECF3DB));
      expect(s.secondary, const Color(0xFF535D52));
      expect(s.error, const Color(0xFF8C1D18));
      expect(s.surface, const Color(0xFFFFFFFF));
      expect(s.onSurface, const Color(0xFF17201A));
      expect(s.surfaceContainerLow, const Color(0xFFF3F6EC));
      expect(s.surfaceContainerHigh, const Color(0xFFF3F6EC));
      expect(s.onSurfaceVariant, const Color(0xFF535D52));
      expect(s.outline, const Color(0xFF77826F));
      expect(s.outlineVariant, const Color(0xFFCBD6BC));
      expect(s.inverseSurface, const Color(0xFF17201A));
      expect(s.inversePrimary, const Color(0xFFFFFFFF));
    });

    test('the roles beyond the scheme', () {
      final theme = AppTheme.of();
      final c = theme.extension<DsColors>()!;
      expect(c, same(DsColors.virno));
      expect(c.page, const Color(0xFFF3F6EC));
      expect(theme.scaffoldBackgroundColor, const Color(0xFFF3F6EC));
      // The side panel is ink; the selected section is a tab of the paper of
      // the page, the same in every section.
      expect(c.navBackground, const Color(0xFF17201A));
      expect(c.navForeground, const Color(0xFFFFFFFF));
      expect(c.navSelectedBackground, c.page);
      expect(c.navSelectedForeground, const Color(0xFF17201A));
      expect(c.navDivider, const Color(0xFF3D4A41));
      expect(c.topBarBackground, c.navBackground);
      // The logo on ink: white letters, a light check mark.
      expect(c.navBrand, const Color(0xFFFFFFFF));
      expect(c.navCheck, const Color(0xFF46DB7F));
      // Green is the check mark and the green band of the login, nothing else.
      expect(c.check, const Color(0xFF00A046));
      expect(c.brandGround, const Color(0xFF00A046));
      expect(c.onBrandGround, const Color(0xFF17201A));
      expect(c.brandGroundCheck, const Color(0xFFFFFFFF));
      expect(c.focusRing, const Color(0xFF17201A));
      expect(c.debit, const Color(0xFF17201A));
      expect(c.credit, const Color(0xFF535D52));
      expect(c.grandTotal, const Color(0xFF17201A));
      expect(c.aiMark, const Color(0xFF17201A));
    });

    test('the tones', () {
      final theme = AppTheme.of();
      final t = theme.extension<DsTones>()!;
      expect(t, same(DsThemes.virno.tones));
      expect(t.success, const Color(0xFF14532D));
      expect(t.warning, const Color(0xFF6B4300));
      expect(t.favourite, const Color(0xFF17201A));
      final s = theme.colorScheme;
      expect(s.toneColor(StatusTone.success), t.success);
      expect(s.toneContainer(StatusTone.warning), t.warningContainer);
      expect(s.favourite, t.favourite);
    });

    test('the form', () {
      final theme = AppTheme.of();
      final f = theme.extension<DsShape>()!;
      expect(f, same(DsShape.virno));
      expect(
        [f.radiusControl, f.radiusCard, f.radiusDialog, f.radiusMark],
        [10, 16, 20, 6],
      );
      expect(
        [DsRadius.control, DsRadius.card, DsRadius.dialog, DsRadius.mark],
        [10, 16, 20, 6],
      );
      expect(f.gridColumnRules, isFalse);
      // ThemeData takes the radii from the form; a layer over the page has an
      // ink outline and no shadow.
      expect(theme.cardTheme.shape, f.tile(theme.colorScheme));
      expect(
        f.tile(theme.colorScheme),
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(f.radiusCard),
          side: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      );
      expect(
        theme.snackBarTheme.shape,
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(f.radiusControl),
        ),
      );
      expect(
        theme.dialogTheme.shape,
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(f.radiusDialog),
          side: f.overlaySide(theme.colorScheme),
        ),
      );
      expect(
        f.overlaySide(theme.colorScheme).color,
        theme.colorScheme.onSurface,
      );
      for (final elevation in [
        theme.dialogTheme.elevation,
        theme.cardTheme.elevation,
        theme.popupMenuTheme.elevation,
      ]) {
        expect(elevation, 0);
      }
      // The three weights of the brand book: a heading is bold.
      expect(theme.textTheme.titleLarge?.fontWeight, DsFontWeight.heading);
      expect(
        theme.dialogTheme.titleTextStyle?.fontWeight,
        DsFontWeight.heading,
      );
    });

    testWidgets('a tooltip keeps the text Material gives it, in the colour '
        'of the theme', (tester) async {
      // The theme sets the color of the tooltip text (a dark theme needs a dark
      // one); otherwise the style is Material's own, so the size of a tooltip
      // does not change.
      TextStyle? material;
      TextStyle? ours;
      final theme = AppTheme.of();
      await tester.pumpWidget(
        MaterialApp(
          theme: theme,
          home: Builder(
            builder: (context) {
              final t = Theme.of(context);
              material = t.textTheme.bodyMedium!.copyWith(
                color: DsColors.virno.onTooltip,
                fontSize: 14,
              );
              ours = t.tooltipTheme.textStyle;
              return const SizedBox.shrink();
            },
          ),
        ),
      );
      expect(ours, material);
      expect(ours?.color, DsColors.virno.onTooltip);
    });

    test('every variant builds its own theme; the default is «virno», '
        'the first', () {
      for (final v in AppThemeVariant.values) {
        expect(AppTheme.of(v).colorScheme, v.spec.scheme);
      }
      expect(AppTheme.of().colorScheme, AppThemeVariant.virno.spec.scheme);
      expect(AppThemeVariant.values.first, AppThemeVariant.virno);
    });

    testWidgets('a bare theme (a test without the app) reads the roles of '
        'the default «virno»', (tester) async {
      DsColors? read;
      await tester.pumpWidget(
        MaterialApp(
          theme: ThemeData(),
          home: Builder(
            builder: (context) {
              read = DsColors.of(context);
              return const SizedBox.shrink();
            },
          ),
        ),
      );
      expect(read, same(DsColors.virno));
    });
  });

  group('«virno»', () {
    final theme = AppTheme.of();
    final s = theme.colorScheme;
    final c = theme.extension<DsColors>()!;

    test('text on every surface reads (contrast ≥ 4.5)', () {
      for (final bg in [
        s.surface,
        s.surfaceContainerLow,
        s.surfaceContainerHigh,
        s.surfaceContainerHighest,
      ]) {
        expect(s.onSurface, _contrastAtLeast(4.5, bg));
        expect(s.onSurfaceVariant, _contrastAtLeast(4.5, bg));
      }
      expect(s.onPrimary, _contrastAtLeast(4.5, s.primary));
      expect(s.primary, _contrastAtLeast(4.5, s.surface));
      expect(s.onPrimaryContainer, _contrastAtLeast(4.5, s.primaryContainer));
      expect(
        s.onSecondaryContainer,
        _contrastAtLeast(4.5, s.secondaryContainer),
      );
      expect(s.error, _contrastAtLeast(4.5, s.surface));
      expect(s.onInverseSurface, _contrastAtLeast(4.5, s.inverseSurface));
    });

    test('every tone reads as text and on its container', () {
      for (final tone in StatusTone.values) {
        expect(
          s.toneColor(tone),
          _contrastAtLeast(3, s.surface),
          reason: '$tone',
        );
        expect(
          s.onToneContainer(tone),
          _contrastAtLeast(4.5, s.toneContainer(tone)),
          reason: '$tone',
        );
      }
    });

    test('debit, credit and the grand total read on a row', () {
      for (final bg in [s.surface, s.surfaceContainerLow, s.primaryContainer]) {
        expect(c.debit, _contrastAtLeast(4.5, bg));
        expect(c.credit, _contrastAtLeast(4.5, bg));
      }
      expect(c.grandTotal, _contrastAtLeast(4.5, s.surface));
      expect(_contrast(c.debit, c.credit), greaterThan(1.0));
      expect(c.debit, isNot(c.credit));
    });

    test('the navigation panel is dark and its text reads', () {
      expect(_luminance(c.navBackground), lessThan(0.05));
      expect(c.navForeground, _contrastAtLeast(4.5, c.navBackground));
      expect(c.navBrand, _contrastAtLeast(4.5, c.navBackground));
      expect(
        c.navSelectedForeground,
        _contrastAtLeast(4.5, c.navSelectedBackground),
      );
    });

    test('the check mark is seen on a sheet, on paper and on the panel', () {
      // A graphic (WCAG 1.4.11): 3 : 1. A word always stands beside it.
      expect(c.check, _contrastAtLeast(3, s.surface));
      expect(c.check, _contrastAtLeast(3, c.page));
      expect(c.navCheck, _contrastAtLeast(3, c.navBackground));
      expect(c.brandGroundCheck, _contrastAtLeast(3, c.brandGround));
      expect(c.onBrandGround, _contrastAtLeast(4.5, c.brandGround));
    });

    test('green belongs to the check mark: no button, link, heading, focus or '
        'selection has it', () {
      for (final v in AppThemeVariant.values) {
        final scheme = v.spec.scheme;
        final colors = v.spec.colors;
        for (final other in [
          scheme.primary,
          scheme.secondary,
          scheme.tertiary,
          scheme.onSurface,
          scheme.onSurfaceVariant,
          scheme.primaryContainer,
          colors.focusRing,
          colors.grandTotal,
          colors.debit,
          colors.credit,
          colors.aiMark,
          ...colors.chartSeries,
        ]) {
          expect(other, isNot(colors.check), reason: v.name);
          expect(other, isNot(colors.navCheck), reason: v.name);
        }
      }
    });

    test('an empty required field has a border of its own', () {
      expect(c.fieldRequiredEmpty, _contrastAtLeast(1.5, s.surface));
      expect(c.fieldRequiredEmpty, isNot(s.outline));
      expect(c.fieldReadOnlyFill, isNot(s.surface));
    });

    test('sizes come from the tokens', () {
      expect(theme.textTheme.bodyLarge?.fontSize, DsFontSize.body);
      expect(theme.textTheme.titleLarge?.fontSize, DsFontSize.headline);
      expect(theme.visualDensity, VisualDensity.compact);
      expect(
        theme.inputDecorationTheme.contentPadding,
        DsFieldStyle.contentPadding,
      );
      expect(theme.cardTheme.shape, DsShape.virno.tile(theme.colorScheme));
    });
  });

  test('the text under a field wraps whole instead of one line with an '
      'ellipsis (the check digit warning under «Код ЄДРПОУ», the bound under '
      '«Дата»)', () {
    final theme = AppTheme.of();
    expect(
      theme.inputDecorationTheme.helperMaxLines,
      DsFieldStyle.messageMaxLines,
    );
    expect(
      theme.inputDecorationTheme.errorMaxLines,
      DsFieldStyle.messageMaxLines,
    );
    expect(DsFieldStyle.messageMaxLines, greaterThanOrEqualTo(100));
  });

  group('under the mouse — much less (DsHover)', () {
    const hovered = {WidgetState.hovered};
    const pressed = {WidgetState.pressed};
    const focused = {WidgetState.focused};
    for (final v in AppThemeVariant.values) {
      final theme = AppTheme.of(v);
      final s = theme.colorScheme;
      test('«${v.label}»: no wave of Material anywhere', () {
        expect(theme.splashFactory, same(NoSplash.splashFactory));
        expect(theme.tabBarTheme.splashFactory, same(NoSplash.splashFactory));
        for (final style in [
          theme.filledButtonTheme.style,
          theme.outlinedButtonTheme.style,
          theme.textButtonTheme.style,
          theme.iconButtonTheme.style,
          theme.segmentedButtonTheme.style,
        ]) {
          // The button takes the theme's NoSplash.
          expect(style?.splashFactory, isNull);
        }
      });

      test('«${v.label}»: an InkWell under the mouse — at most 6 %, a press '
          'at most 10 %', () {
        expect(theme.hoverColor.a, lessThanOrEqualTo(0.06));
        expect(theme.highlightColor.a, lessThanOrEqualTo(0.10));
        for (final style in [
          theme.outlinedButtonTheme.style!,
          theme.textButtonTheme.style!,
          theme.iconButtonTheme.style!,
          theme.segmentedButtonTheme.style!,
        ]) {
          final overlay = style.overlayColor!;
          expect(overlay.resolve(hovered)!.a, lessThanOrEqualTo(0.06));
          expect(overlay.resolve(pressed)!.a, lessThanOrEqualTo(0.10));
          // The keyboard focus keeps Material 3's state layer.
          expect(overlay.resolve(focused)!.a, closeTo(0.10, 0.005));
        }
      });

      test('«${v.label}»: no ink of a tab under the mouse or a press (the '
          'strip draws the light fill of a tab not current)', () {
        final overlay = theme.tabBarTheme.overlayColor!;
        expect(overlay.resolve(hovered), Colors.transparent);
        expect(overlay.resolve(pressed), Colors.transparent);
        expect(overlay.resolve(focused), isNull);
      });

      test('«${v.label}»: a check box, a radio button, a switch — no '
          'fill under the mouse or a press; the focus is Material\'s', () {
        for (final overlay in [
          theme.checkboxTheme.overlayColor!,
          theme.radioTheme.overlayColor!,
          theme.switchTheme.overlayColor!,
        ]) {
          expect(overlay.resolve(hovered), Colors.transparent);
          expect(overlay.resolve(pressed), Colors.transparent);
          expect(overlay.resolve(focused), isNull);
        }
      });

      test(
        '«${v.label}»: what has the keyboard has the fill of a selection',
        () {
          expect(theme.focusColor, s.primaryContainer);
        },
      );
    }

    test('a tooltip comes to a mouse that rests: 700 ms, the theme\'s', () {
      expect(DsDuration.tooltipWait, const Duration(milliseconds: 700));
      for (final v in AppThemeVariant.values) {
        expect(
          AppTheme.of(v).tooltipTheme.waitDuration,
          DsDuration.tooltipWait,
        );
      }
    });

    test('the side menu: a fill of the panel\'s text under the mouse, none '
        'on the selected entry, none under a press or the focus', () {
      const text = Color(0xFF203040);
      final entry = DsHover.navItem(text, selected: false);
      final chosen = DsHover.navItem(text, selected: true);
      final fill = entry.resolve(hovered)!;
      expect(fill.a, inInclusiveRange(0.04, 0.06));
      expect(fill.withValues(alpha: 1), text);
      expect(chosen.resolve(hovered), Colors.transparent);
      expect(entry.resolve(pressed), Colors.transparent);
      // The keyboard focus is a ring, not the light fill of the theme, on which
      // the white text of a dark panel would vanish (`nav_ink_test.dart`).
      expect(entry.resolve(focused), Colors.transparent);
      expect(chosen.resolve(focused), Colors.transparent);
      expect(DsHover.fade, Duration.zero);
    });
  });

  test('the stored variant is read back; nothing stored — «virno»', () {
    expect(StoreKeys.themeVariant, 'ui.theme');
    expect(AppThemeVariant.parse(null), AppThemeVariant.virno);
    // «Класична» no longer exists: a user who has it stored gets the default
    // theme from the first frame, without a migration.
    expect(AppThemeVariant.parse('classic'), AppThemeVariant.virno);
    expect(AppThemeVariant.parse('evening'), AppThemeVariant.evening);
    // «Сучасна» and «Затишна» were removed: the stored code reads as the
    // default.
    expect(AppThemeVariant.parse('modern'), AppThemeVariant.virno);
    expect(AppThemeVariant.parse('cozy'), AppThemeVariant.virno);
    expect(AppThemeVariant.parse('dark-purple'), AppThemeVariant.virno);
  });
}
