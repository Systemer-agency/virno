// The color theme of the client («Теми й кольорові ролі»): «virno» is the
// default; its key colors, tones and form are a recorded snapshot, and each
// accounting area has its own accent. The contract of every theme
// (completeness, contrast, layout) is in theme_contract_test.dart,
// theme_contrast_test.dart and theme_layout_test.dart.
import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/sections.dart';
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

/// Section codes of `meta.sections` (engine/src/sections.rs and the modules). A
/// section of the accounting area [area] (`null`: one the client does not
/// know).
SectionInfo _section(AccountingArea? area) => SectionInfo(
  code: area?.name ?? 'new_module',
  label: area?.name ?? 'new_module',
  order: 0,
  accent: area,
);

/// Every area the client knows and one it does not (a newer server).
const _areas = <AccountingArea?>[...AccountingArea.values, null];

void main() {
  group('«virno» is the default and does not change', () {
    // Recorded when «virno» became the default and «Сучасна» and «Затишна»
    // were removed: a change here changes what users see, and is made on
    // purpose.
    test('the colour scheme', () {
      final s = AppTheme.of().colorScheme;
      expect(s, DsThemes.virno.scheme);
      expect(s.brightness, Brightness.light);
      expect(s.primary, const Color(0xFF17594A));
      expect(s.onPrimary, const Color(0xFFFFFFFF));
      expect(s.primaryContainer, const Color(0xFFECE8FD));
      expect(s.secondary, const Color(0xFF4F665D));
      expect(s.error, const Color(0xFFB3261E));
      expect(s.surface, const Color(0xFFFFFFFF));
      expect(s.onSurface, const Color(0xFF17201D));
      expect(s.surfaceContainerLow, const Color(0xFFF5F8F7));
      expect(s.surfaceContainerHigh, const Color(0xFFF2F6F4));
      expect(s.onSurfaceVariant, const Color(0xFF55635D));
      expect(s.outline, const Color(0xFF84918B));
      expect(s.outlineVariant, const Color(0xFFE0E7E3));
      expect(s.inverseSurface, const Color(0xFF12382F));
      expect(s.inversePrimary, const Color(0xFFC8B6F6));
    });

    test('the roles beyond the scheme', () {
      final theme = AppTheme.of();
      final c = theme.extension<DsColors>()!;
      expect(c, same(DsColors.virno));
      expect(c.page, const Color(0xFFF5F8F7));
      // The fir menu of the identity: not a yellow one (not as in 1С).
      expect(c.navBackground, const Color(0xFF164439));
      expect(c.navBackgroundEnd, const Color(0xFF0C2A23));
      expect(c.navGlow, const Color(0x3879DDB6));
      expect(c.navForeground, const Color(0xFFDDE5E0));
      // The selected section is a crocus pill, the same in every section.
      expect(c.navSelectedBackground, const Color(0xFFC8B6F6));
      expect(c.navSelectedBar, const Color(0xFF5A3FBF));
      // The logo: white and crocus on the fir, fir and violet on a sheet.
      expect(c.navBrand, const Color(0xFFFFFFFF));
      expect(c.navBrandTick, const Color(0xFFC8B6F6));
      expect(c.surfaceBrand, const Color(0xFF12382F));
      expect(c.surfaceBrandTick, const Color(0xFF5A3FBF));
      expect(c.topBarBackground, const Color(0xFFFFFFFF));
      expect(c.focusRing, const Color(0xFF5A3FBF));
      expect(c.debit, const Color(0xFF1F5C94));
      expect(c.credit, const Color(0xFF8A4B08));
      expect(c.grandTotal, const Color(0xFF17594A));
      expect(c.gridStripe, const Color(0xFFF9FBFA));
      expect(c.aiMark, const Color(0xFFA6257F));
      expect(c.pageAccent, isNull);
      // A dark menu takes lighter accents than a white page.
      expect(c.pageAccents, hasLength(AccountingArea.values.length));
      expect(c.accents, hasLength(AccountingArea.values.length));
      expect(theme.scaffoldBackgroundColor, const Color(0xFFF5F8F7));
    });

    test('the tones', () {
      final theme = AppTheme.of();
      final t = theme.extension<DsTones>()!;
      expect(t, same(DsThemes.virno.tones));
      expect(t.success, const Color(0xFF1E7347));
      expect(t.warning, const Color(0xFF8A5A00));
      expect(t.favourite, const Color(0xFF9A7400));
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
        [f.radiusControl, f.radiusCard, f.radiusDialog, f.radiusNavItem],
        [10, 16, 20, 12],
      );
      expect(
        [DsRadius.control, DsRadius.card, DsRadius.dialog, DsRadius.navItem],
        [10, 16, 20, 12],
      );
      expect(f.pillRadius, isNull);
      expect(f.pillShape, const StadiumBorder());
      expect(
        [
          f.elevationSurface,
          f.elevationMenu,
          f.elevationCard,
          f.elevationDialog,
        ],
        [1.5, 10, 14, 18],
      );
      expect(f.flatOverlays, isTrue);
      expect(f.buttonSheen, 0.10);
      expect(f.gridStripes, isTrue);
      expect(f.gridColumnRules, isFalse);
      expect(f.gridRowRules, isFalse);
      expect(f.gridFooterRule, GridFooterRule.single);
      expect(f.gridSelectionBar, isTrue);
      expect(f.headingWeight, DsFontWeight.strong);
      expect(f.statusPills, isTrue);
      // ThemeData takes the radii, the dialog shadow and the title weight from
      // the form.
      expect(
        theme.cardTheme.shape,
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(f.radiusCard),
          side: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      );
      expect(
        theme.dialogTheme.shape,
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(f.radiusDialog),
          side: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      );
      expect(theme.dialogTheme.elevation, f.elevationDialog);
      expect(theme.textTheme.titleLarge?.fontWeight, f.headingWeight);
      expect(theme.textTheme.titleMedium?.fontWeight, f.headingWeight);
      expect(theme.dialogTheme.titleTextStyle?.fontWeight, f.headingWeight);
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
      for (final area in _areas) {
        expect(
          c.navSelectedForeground,
          _contrastAtLeast(4.5, c.navSelectedFill(_section(area))),
          reason: '$area',
        );
      }
    });

    test('every area has an accent seen on the panel and on a page', () {
      for (final area in _areas) {
        final accent = c.accentOf(area);
        final onPage = c.pageAccentOf(area);
        expect(accent, isNotNull, reason: '$area');
        expect(onPage, isNotNull, reason: '$area');
        // Icons and a 2 px bar: non-text contrast (WCAG 1.4.11) ≥ 3.
        expect(accent, _contrastAtLeast(3, c.navBackground), reason: '$area');
        expect(onPage, _contrastAtLeast(3, s.surface), reason: '$area');
      }
    });

    test('an area the client does not know gets the neutral accent', () {
      // A newer server names an area this client has no hue for: the
      // section is drawn, in the hue of the service sections.
      final unknown = SectionInfo.fromJson({
        'code': 'new_module',
        'label': 'Новий модуль',
        'order': 160,
        'accent': 'SPACE_TRAVEL',
      });
      expect(unknown.accent, isNull);
      const service = Color(0xFFBCC9C2);
      expect(c.accentOf(unknown.accent), service);
      expect(c.accentOf(null), c.accentOf(AccountingArea.service));
      expect(c.navIcon(unknown, selected: false), service);
      final page = DsColors.withPageAccent(theme, unknown);
      expect(
        page.extension<DsColors>()!.pageAccent,
        c.pageAccentOf(AccountingArea.service),
      );
    });

    test('the theme of a page with the same accent is the same theme: the '
        'shell built again does not build its page anew', () {
      SectionInfo of(AccountingArea area) => SectionInfo.fromJson({
        'code': 'x',
        'label': 'x',
        'order': 1,
        'accent': area.wire,
      });
      final sales = DsColors.withPageAccent(theme, of(AccountingArea.sales));
      // Another section object of the same area (a new list of sections) and an
      // equal copy of the theme (`Theme.of` localizes it again now and then)
      // give the same theme.
      expect(
        DsColors.withPageAccent(theme, of(AccountingArea.sales)),
        same(sales),
      );
      expect(
        DsColors.withPageAccent(theme.copyWith(), of(AccountingArea.sales)),
        same(sales),
      );
      expect(sales.extension<DsColors>()!.pageAccent, isNotNull);
      final stock = DsColors.withPageAccent(theme, of(AccountingArea.stock));
      expect(stock, isNot(same(sales)));
      expect(
        stock.extension<DsColors>()!.pageAccent,
        c.pageAccentOf(AccountingArea.stock),
      );
      expect(DsColors.withPageAccent(theme, null), same(theme));
      // Another theme from the settings (or from another database) with the
      // same section gets its own colors immediately, never the theme kept
      // before.
      for (final v in AppThemeVariant.values) {
        final other = AppTheme.of(v);
        final page = DsColors.withPageAccent(other, of(AccountingArea.sales));
        final colors = page.extension<DsColors>()!;
        final base = other.extension<DsColors>()!;
        expect(page.colorScheme, other.colorScheme, reason: '$v');
        expect(colors.page, base.page, reason: '$v');
        expect(
          colors.pageAccent,
          base.pageAccentOf(AccountingArea.sales),
          reason: '$v',
        );
        if (v != AppThemeVariant.virno) expect(page, isNot(same(sales)));
      }
    });

    test('a page without a section has no accent', () {
      final page = DsColors.withPageAccent(theme, null);
      expect(page.extension<DsColors>()!.pageAccent, isNull);
    });

    test('the accent is the area of the section, its hue the client\'s', () {
      for (final area in AccountingArea.values) {
        final section = SectionInfo.fromJson({
          'code': 'x',
          'label': 'x',
          'order': 1,
          'accent': area.wire,
        });
        expect(section.accent, area);
        expect(c.navIcon(section, selected: false), c.accentOf(area));
      }
      // One hue per area: the colour says where the user works.
      final hues = {for (final a in AccountingArea.values) c.accentOf(a)};
      expect(hues, hasLength(AccountingArea.values.length));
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
      expect(theme.cardTheme.shape, isA<RoundedRectangleBorder>());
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

      test('«${v.label}»: the focus colour is Material\'s own', () {
        final material = ThemeData(
          useMaterial3: true,
          colorScheme: s,
          brightness: s.brightness,
        );
        expect(theme.focusColor, material.focusColor);
      });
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
        'on the selected entry, none under a press', () {
      const text = Color(0xFF203040);
      final entry = DsHover.navItem(text, selected: false);
      final chosen = DsHover.navItem(text, selected: true);
      final fill = entry.resolve(hovered)!;
      expect(fill.a, inInclusiveRange(0.04, 0.06));
      expect(fill.withValues(alpha: 1), text);
      expect(chosen.resolve(hovered), Colors.transparent);
      expect(entry.resolve(pressed), Colors.transparent);
      expect(entry.resolve(focused), isNull);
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
