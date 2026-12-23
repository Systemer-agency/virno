// Every theme is complete: a theme is a `const DsThemeSpec` whose parts and
// roles are required, so a theme that lacks one does not compile. Here every
// theme of the registry builds, is named in `AppThemeVariant` and in the
// Makefile, is read back from the store, and keeps the rules of form that a
// theme may not break.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

void main() {
  test('AppThemeVariant names every theme of the registry, in its order', () {
    expect([for (final v in AppThemeVariant.values) v.spec], DsThemes.all);
    for (final v in AppThemeVariant.values) {
      expect(v.spec.code, v.name);
      expect(v.label, v.spec.label);
    }
    expect(DsThemes.all.first, same(DsThemes.chekchek));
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

      test('has an accent for every area and six series of a chart', () {
        for (final a in AccountingArea.values) {
          expect(spec.colors.accentOf(a), isNotNull, reason: '$a');
          expect(spec.colors.pageAccentOf(a), isNotNull, reason: '$a');
        }
        expect(spec.colors.chartSeries, hasLength(6));
      });

      test('keeps the form a theme may change', () {
        final f = spec.shape;
        // A heading is the same weight or thinner, never heavier: a thinner
        // text is narrower and does not overflow its line.
        expect(
          f.headingWeight.value,
          lessThanOrEqualTo(DsFontWeight.strong.value),
        );
        // A radius takes no room (the layout test). The limit of 20 is the
        // radius of the dialog of «chek chek», the roundest theme.
        for (final r in [
          f.radiusControl,
          f.radiusCard,
          f.radiusDialog,
          f.radiusNavItem,
        ]) {
          expect(r, inInclusiveRange(0, 20));
        }
        for (final e in [f.elevationMenu, f.elevationCard, f.elevationDialog]) {
          expect(e, greaterThanOrEqualTo(0));
        }
        // The tint of a selected menu entry is a fraction.
        expect(spec.colors.navSelectedTint, inInclusiveRange(0, 1));
      });
    });
  }

  test('the headings take the font of the theme, the text and the figures '
      'Liberation Sans in every theme', () {
    for (final v in AppThemeVariant.values) {
      final t = AppTheme.of(v).textTheme;
      for (final heading in [t.titleLarge, t.titleMedium, t.headlineSmall]) {
        expect(heading?.fontFamily, v.spec.headingFont, reason: v.name);
      }
      for (final body in [
        t.bodyLarge,
        t.bodyMedium,
        t.bodySmall,
        t.labelLarge,
      ]) {
        expect(body?.fontFamily, AppTheme.fontFamily, reason: v.name);
      }
    }
    // Only the theme of the identity has its own font for headings; a letter it
    // lacks comes from Liberation Sans.
    expect(
      [
        for (final v in AppThemeVariant.values)
          if (v.spec.headingFont != AppTheme.fontFamily) v,
      ],
      [AppThemeVariant.chekchek],
    );
    expect(DsThemes.chekchek.headingFont, 'Inter Tight');
    expect(
      AppTheme.of(AppThemeVariant.chekchek)
          .textTheme
          .titleLarge
          ?.fontFamilyFallback,
      [AppTheme.fontFamily],
    );
  });

  test('the default theme is «chek chek»', () {
    // «chek chek» is the default, and `AppThemeVariant.byDefault` is the only
    // switch for it.
    expect(AppThemeVariant.byDefault, AppThemeVariant.chekchek);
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
