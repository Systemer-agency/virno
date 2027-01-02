// Every color pair of every theme is readable (WCAG 2.2 AA): a pair below its
// threshold fails with the theme, the pair, both colors and the ratio. The test
// also keeps the table test/core/theme/themes-contrast.md up to date:
// `THEMES_UPDATE=1` writes it.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import 'theme_contrast.dart';

const _tablePath = 'test/core/theme/themes-contrast.md';

void main() {
  for (final spec in DsThemes.all) {
    test('«${spec.label}»: every pair reads (AA)', () {
      final failures = contrastFailures(spec);
      if (failures.isNotEmpty) {
        fail('Пари нижче порога WCAG 2.2 AA:\n${failures.join('\n')}');
      }
    });
  }

  group('the test itself', () {
    // Spoiling any pair of a theme fails it: each pair is checked, none is
    // hidden behind another.
    final base = DsThemes.virno;

    DsThemeSpec spoiled({
      ColorScheme? scheme,
      DsColors? colors,
      DsTones? tones,
    }) => DsThemeSpec(
      code: 'spoiled',
      label: 'Зіпсована',
      description: '',
      scheme: scheme ?? base.scheme,
      tones: tones ?? base.tones,
      colors: colors ?? base.colors,
      sections: base.sections,
      shape: base.shape,
    );

    test('a sound theme has no failure', () {
      expect(contrastFailures(base), isEmpty);
    });

    test('every pair can fail on its own', () {
      // For each pair: make its colour the colour of its background (1 : 1)
      // through the role it is read from, and expect a failure naming it.
      final pairs = contrastPairs(base);
      var spoiledPairs = 0;
      for (final p in pairs) {
        final variants = _spoilers(base, p.what, p.on);
        expect(variants, isNotEmpty, reason: 'no role gives «${p.name}»');
        final failing = variants.any(
          (spec) =>
              contrastFailures(spec).any((f) => f.contains(': ${p.name} — ')),
        );
        expect(failing, isTrue, reason: p.name);
        spoiledPairs++;
      }
      expect(spoiledPairs, pairs.length);
    });

    test('a failure names the theme, the pair, the colours and the ratio', () {
      final spec = spoiled(
        colors: base.colors.copyWith(fieldHint: const Color(0xFFE5E7EB)),
      );
      final failures = contrastFailures(spec);
      // The hint is read on a surface and on the background of a dialog.
      expect(failures, [
        '«Зіпсована»: fieldHint (підказка в полі) / surface — #E5E7EB на '
            '#FFFFFF: 1,24 < 4,50',
        '«Зіпсована»: fieldHint (підказка в полі) / dialog — #E5E7EB на '
            '#FFFFFF: 1,24 < 4,50',
      ]);
    });
  });

  test('the table of the documentation is fresh', () {
    final table = contrastTable(DsThemes.all);
    final file = File(_tablePath);
    if (Platform.environment['THEMES_UPDATE'] == '1') {
      file.writeAsStringSync(table);
      return;
    }
    expect(
      file.existsSync() ? file.readAsStringSync() : '',
      table,
      reason:
          'test/core/theme/themes-contrast.md відстала від тем: '
          'THEMES_UPDATE=1 flutter test test/core/theme/'
          'theme_contrast_test.dart',
    );
  });
}

/// Copies of [spec] with one role changed so that [what] becomes [on] (or [on]
/// becomes [what]): every role of the scheme, the tones and the colors that
/// holds [what] or [on] is tried.
List<DsThemeSpec> _spoilers(DsThemeSpec spec, Color what, Color on) {
  final out = <DsThemeSpec>[];
  DsThemeSpec with_({
    ColorScheme? s,
    DsColors? c,
    DsTones? t,
    DsSections? sections,
  }) => DsThemeSpec(
    code: spec.code,
    label: spec.label,
    description: spec.description,
    scheme: s ?? spec.scheme,
    tones: t ?? spec.tones,
    colors: c ?? spec.colors,
    sections: sections ?? spec.sections,
    shape: spec.shape,
  );
  for (final (from, to) in [(what, on), (on, what)]) {
    final s = spec.scheme;
    Color? v(Color x) => x == from ? to : null;
    // The scheme, role by role.
    final schemes = <ColorScheme>[
      if (v(s.primary) case final x?) s.copyWith(primary: x),
      if (v(s.onPrimary) case final x?) s.copyWith(onPrimary: x),
      if (v(s.primaryContainer) case final x?) s.copyWith(primaryContainer: x),
      if (v(s.onPrimaryContainer) case final x?)
        s.copyWith(onPrimaryContainer: x),
      if (v(s.secondaryContainer) case final x?)
        s.copyWith(secondaryContainer: x),
      if (v(s.onSecondaryContainer) case final x?)
        s.copyWith(onSecondaryContainer: x),
      if (v(s.tertiary) case final x?) s.copyWith(tertiary: x),
      if (v(s.tertiaryContainer) case final x?)
        s.copyWith(tertiaryContainer: x),
      if (v(s.onTertiaryContainer) case final x?)
        s.copyWith(onTertiaryContainer: x),
      if (v(s.error) case final x?) s.copyWith(error: x),
      if (v(s.errorContainer) case final x?) s.copyWith(errorContainer: x),
      if (v(s.onErrorContainer) case final x?) s.copyWith(onErrorContainer: x),
      if (v(s.surface) case final x?) s.copyWith(surface: x),
      if (v(s.onSurface) case final x?) s.copyWith(onSurface: x),
      if (v(s.onSurfaceVariant) case final x?) s.copyWith(onSurfaceVariant: x),
      if (v(s.surfaceContainerHigh) case final x?)
        s.copyWith(surfaceContainerHigh: x),
      if (v(s.surfaceContainerHighest) case final x?)
        s.copyWith(surfaceContainerHighest: x),
      if (v(s.outline) case final x?) s.copyWith(outline: x),
      if (v(s.inverseSurface) case final x?) s.copyWith(inverseSurface: x),
      if (v(s.onInverseSurface) case final x?) s.copyWith(onInverseSurface: x),
    ];
    out.addAll(schemes.map((x) => with_(s: x)));
    final t = spec.tones;
    final tones = <DsTones>[
      if (v(t.success) case final x?) t.copyWith(success: x),
      if (v(t.successContainer) case final x?) t.copyWith(successContainer: x),
      if (v(t.onSuccessContainer) case final x?)
        t.copyWith(onSuccessContainer: x),
      if (v(t.warning) case final x?) t.copyWith(warning: x),
      if (v(t.warningContainer) case final x?) t.copyWith(warningContainer: x),
      if (v(t.onWarningContainer) case final x?)
        t.copyWith(onWarningContainer: x),
      if (v(t.favourite) case final x?) t.copyWith(favourite: x),
    ];
    out.addAll(tones.map((x) => with_(t: x)));
    final c = spec.colors;
    final colors = <DsColors>[
      if (v(c.page) case final x?) c.copyWith(page: x),
      if (v(c.navBackground) case final x?) c.copyWith(navBackground: x),
      if (v(c.navField) case final x?) c.copyWith(navField: x),
      if (v(c.navCheck) case final x?) c.copyWith(navCheck: x),
      if (v(c.check) case final x?) c.copyWith(check: x),
      if (v(c.brandGround) case final x?) c.copyWith(brandGround: x),
      if (v(c.onBrandGround) case final x?) c.copyWith(onBrandGround: x),
      if (v(c.brandGroundCheck) case final x?) c.copyWith(brandGroundCheck: x),
      if (v(c.overlay) case final x?) c.copyWith(overlay: x),
      if (v(c.navForeground) case final x?) c.copyWith(navForeground: x),
      if (v(c.navMuted) case final x?) c.copyWith(navMuted: x),
      if (v(c.navSelectedForeground) case final x?)
        c.copyWith(navSelectedForeground: x),
      if (v(c.navSelectedBackground) case final x?)
        c.copyWith(navSelectedBackground: x),
      if (v(c.navBrand) case final x?) c.copyWith(navBrand: x),
      if (v(c.topBarBackground) case final x?) c.copyWith(topBarBackground: x),
      if (v(c.debit) case final x?) c.copyWith(debit: x),
      if (v(c.credit) case final x?) c.copyWith(credit: x),
      if (v(c.grandTotal) case final x?) c.copyWith(grandTotal: x),
      if (v(c.deletedRowText) case final x?) c.copyWith(deletedRowText: x),
      if (v(c.gridHeaderText) case final x?) c.copyWith(gridHeaderText: x),
      if (v(c.fieldReadOnlyFill) case final x?)
        c.copyWith(fieldReadOnlyFill: x),
      if (v(c.fieldRequiredEmpty) case final x?)
        c.copyWith(fieldRequiredEmpty: x),
      if (v(c.fieldHint) case final x?) c.copyWith(fieldHint: x),
      if (v(c.focusRing) case final x?) c.copyWith(focusRing: x),
      if (v(c.tooltip) case final x?) c.copyWith(tooltip: x),
      if (v(c.onTooltip) case final x?) c.copyWith(onTooltip: x),
      if (v(c.aiMark) case final x?) c.copyWith(aiMark: x),
      if (v(c.onAiMark) case final x?) c.copyWith(onAiMark: x),
      for (final (i, x) in c.chartSeries.indexed)
        if (x == from) c.copyWith(chartSeries: [...c.chartSeries]..[i] = to),
    ];
    out.addAll(colors.map((x) => with_(c: x)));
    for (final kind in DsSectionKind.values) {
      final look = spec.sections.of(kind);
      DsSection one({
        Color? band,
        Color? dark,
        Color? muted,
        Color? error,
        Color? warning,
        Color? success,
      }) => DsSection(
        band: band ?? look.band,
        dark: dark ?? look.dark,
        tint: look.tint,
        muted: muted ?? look.muted,
        error: error ?? look.error,
        warning: warning ?? look.warning,
        success: success ?? look.success,
      );
      for (final spoiled in [
        if (v(look.band) case final x?) one(band: x),
        if (v(look.dark) case final x?) one(dark: x),
        if (v(look.muted) case final x?) one(muted: x),
        if (v(look.error) case final x?) one(error: x),
        if (v(look.warning) case final x?) one(warning: x),
        if (v(look.success) case final x?) one(success: x),
      ]) {
        out.add(with_(sections: _with(spec.sections, kind, spoiled)));
      }
    }
  }
  return out;
}

/// [all] with the look of [kind] changed to [look].
DsSections _with(DsSections all, DsSectionKind kind, DsSection look) {
  DsSection at(DsSectionKind k) => k == kind ? look : all.of(k);
  return DsSections(
    desk: at(DsSectionKind.desk),
    sales: at(DsSectionKind.sales),
    purchases: at(DsSectionKind.purchases),
    stock: at(DsSectionKind.stock),
    bank: at(DsSectionKind.bank),
    assets: at(DsSectionKind.assets),
    people: at(DsSectionKind.people),
    payroll: at(DsSectionKind.payroll),
    vat: at(DsSectionKind.vat),
    localTaxes: at(DsSectionKind.localTaxes),
    reports: at(DsSectionKind.reports),
    closing: at(DsSectionKind.closing),
    admin: at(DsSectionKind.admin),
  );
}
