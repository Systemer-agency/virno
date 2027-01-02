// Every theme is complete: a theme is a `const DsThemeSpec` whose parts and
// roles are required, so a theme that lacks one does not compile. Here every
// theme of the registry builds, is named in `AppThemeVariant` and in the
// Makefile, is read back from the store, and keeps the rules of form that a
// theme may not break.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show BorderSide;
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

void main() {
  test('AppThemeVariant names every theme of the registry, in its order', () {
    expect([for (final v in AppThemeVariant.values) v.spec], DsThemes.all);
    for (final v in AppThemeVariant.values) {
      expect(v.spec.code, v.name);
      expect(v.label, v.spec.label);
    }
    expect(DsThemes.all.first, same(DsThemes.virno));
    expect({
      for (final t in DsThemes.all) t.code,
    }, hasLength(DsThemes.all.length));
    expect({
      for (final t in DsThemes.all) t.label,
    }, hasLength(DsThemes.all.length));
  });

  for (final v in AppThemeVariant.values) {
    final spec = v.spec;
    group('«${spec.label}»', () {
      test('builds with every part installed', () {
        final theme = AppTheme.of(v);
        expect(theme.colorScheme, spec.scheme);
        expect(theme.brightness, spec.brightness);
        expect(theme.extension<DsColors>(), same(spec.colors));
        expect(theme.extension<DsTones>(), same(spec.tones));
        expect(theme.extension<DsShape>(), same(spec.shape));
        expect(theme.scaffoldBackgroundColor, spec.colors.page);
        expect(DsTones.forScheme(theme.colorScheme), same(spec.tones));
      });

      test('has a name, a description and a code', () {
        expect(spec.label, isNotEmpty);
        expect(spec.description, endsWith('.'));
        expect(spec.code, matches(RegExp(r'^[a-z]+$')));
      });

      test('is read back from the store', () {
        expect(AppThemeVariant.parse(spec.code), v);
      });

      test('has six series of a chart', () {
        expect(spec.colors.chartSeries, hasLength(6));
      });

      test('keeps the form a theme may change', () {
        final f = spec.shape;
        // A radius takes no room (the layout test). The larger the tile, the
        // rounder: no theme is rounder than the brand book.
        for (final (radius, most) in [
          (f.radiusMark, DsRadius.mark),
          (f.radiusControl, DsRadius.control),
          (f.radiusCard, DsRadius.card),
          (f.radiusDialog, DsRadius.dialog),
        ]) {
          expect(radius, inInclusiveRange(0, most));
        }
        expect(DsRadius.control, lessThan(DsRadius.card));
        expect(DsRadius.card, lessThan(DsRadius.dialog));
      });

      test('a tile and a dialog have no shadow; a layer over the page has an '
          'outline of ink, or a soft one with a shadow', () {
        final theme = AppTheme.of(v);
        final shape = spec.shape;
        final scheme = spec.scheme;
        expect(theme.shadowColor.a, 0);
        expect(scheme.shadow.a, 0);
        expect(theme.cardTheme.elevation, 0);
        expect(theme.dialogTheme.elevation, 0);
        expect(theme.popupMenuTheme.elevation, shape.overlayElevation);
        final side = shape.overlaySide(scheme);
        if (shape.outlined) {
          expect(side.color, scheme.onSurface);
          expect(shape.tileSide(scheme).color, scheme.outlineVariant);
          expect(shape.overlayShadow(scheme), isEmpty);
          expect(shape.overlayElevation, 0);
          expect(shape.overlayShadowColor(scheme).a, 0);
        } else {
          expect(side.color, scheme.onSurface.withValues(alpha: side.color.a));
          expect(side.color.a, lessThan(0.1));
          expect(shape.tileSide(scheme), BorderSide.none);
          expect(shape.overlayShadow(scheme), isNotEmpty);
          expect(shape.overlayElevation, greaterThan(0));
        }
      });

      test('a theme with a line around its blocks keeps one ground for every '
          'section', () {
        final bands = {
          for (final k in DsSectionKind.values) spec.sections.of(k).band,
        };
        if (spec.shape.outlined) {
          expect(bands, {spec.colors.page});
        }
      });
    });
  }

  test('every theme has the two fonts of the brand book, with Liberation Sans '
      'behind them for a character they lack', () {
    expect(AppTheme.fontFamily, 'Virno Sans');
    expect(DsFont.display, 'Virno Display');
    expect(DsFont.fallback, 'Liberation Sans');
    for (final v in AppThemeVariant.values) {
      final t = AppTheme.of(v).textTheme;
      // The title of a page and a large amount.
      for (final style in [t.titleLarge, t.headlineSmall]) {
        expect(style?.fontFamily, DsFont.display, reason: v.name);
        expect(style?.fontFamilyFallback, [
          DsFont.text,
          DsFont.fallback,
        ], reason: v.name);
      }
      for (final style in [
        t.titleMedium,
        t.bodyLarge,
        t.bodyMedium,
        t.bodySmall,
        t.labelLarge,
      ]) {
        expect(style?.fontFamily, AppTheme.fontFamily, reason: v.name);
        expect(style?.fontFamilyFallback, [DsFont.fallback], reason: v.name);
      }
    }
  });

  test('the default theme is «virno»', () {
    // «virno» is the default, and `AppThemeVariant.byDefault` is the only
    // switch for it.
    expect(AppThemeVariant.byDefault, AppThemeVariant.virno);
  });

  test('an unknown stored value and «Класична» read as the default theme', () {
    expect(AppThemeVariant.parse(null), AppThemeVariant.byDefault);
    expect(AppThemeVariant.parse('classic'), AppThemeVariant.byDefault);
    expect(AppThemeVariant.parse('dark-purple'), AppThemeVariant.byDefault);
  });

  test('themes.mk runs the suite in every theme', () {
    // The list of the themes the target runs (themes.mk, included by the
    // Makefile of the repository).
    final makefile = File('themes.mk').readAsStringSync();
    final line = RegExp(
      r'^APP_THEMES := (.*)$',
      multiLine: true,
    ).firstMatch(makefile);
    expect(line, isNotNull, reason: 'APP_THEMES у themes.mk');
    expect(line![1]!.trim().split(RegExp(r'\s+')), [
      for (final v in AppThemeVariant.values) v.name,
    ]);
  });
}
