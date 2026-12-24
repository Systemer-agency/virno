// The color pairs that every theme must keep readable (WCAG 2.2 AA): text at
// 4.5: 1 (SC 1.4.3); borders, the focus, icons and bars at 3 : 1 (SC 1.4.11).
// The client has no large text: a page title is 20 px, so it counts as body
// text. The same list produces the table test/core/theme/themes-contrast.md.
import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/ui/ds/ds.dart';

/// Thresholds of WCAG 2.2 AA.
const textContrast = 4.5;
const controlContrast = 3.0;

/// Relative luminance of [c] (WCAG 2.x).
double luminance(Color c) {
  double channel(double v) =>
      v <= 0.03928 ? v / 12.92 : math.pow((v + 0.055) / 1.055, 2.4).toDouble();
  return 0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b);
}

/// Contrast ratio of [a] and [b], 1…21. A translucent colour is laid on
/// the other one first.
double contrast(Color a, Color b) {
  final fg = a.a < 1 ? Color.alphaBlend(a, b) : a;
  final la = luminance(fg);
  final lb = luminance(b);
  return (math.max(la, lb) + 0.05) / (math.min(la, lb) + 0.05);
}

/// One pair: [what] on [on], at least [min].
typedef ContrastPair = ({String name, Color what, Color on, double min});

/// A section of the area [area], for the roles that depend on it.
SectionInfo _section(AccountingArea area) =>
    SectionInfo(code: area.name, label: area.name, order: 0, accent: area);

/// Ukrainian names of the areas in the table.
const areaNames = {
  AccountingArea.general: 'загальне',
  AccountingArea.money: 'гроші',
  AccountingArea.sales: 'продаж',
  AccountingArea.purchases: 'закупівля',
  AccountingArea.stock: 'майно й запаси',
  AccountingArea.people: 'люди',
  AccountingArea.taxes: 'податки',
  AccountingArea.reporting: 'звітність',
  AccountingArea.service: 'службові',
};

/// Names of the series of a chart (`DsColors.chartSeries`).
const _seriesNames = [
  'загальне',
  'гроші',
  'закупівля',
  'люди',
  'податки',
  'запаси',
];

/// Every pair of [spec], in the order of the table.
List<ContrastPair> contrastPairs(DsThemeSpec spec) {
  final s = spec.scheme;
  final c = spec.colors;
  final t = spec.tones;
  final selection = s.primaryContainer;
  final gridHeader = s.surfaceContainerHigh;
  // The background of a dialog and of a card of the cascade (`DsDialog.surface`):
  // the label, the message and the border of a field sit on it.
  final dialog = c.overlay;
  // The side menu goes from navBackground down to navBackgroundEnd and is lit in
  // its lower corner: its text reads at both ends and on the light.
  final navEnd = c.navBackgroundEnd;
  final navLit = switch (c.navGlow) {
    final glow? => Color.alphaBlend(glow, navEnd ?? c.navBackground),
    null => null,
  };
  ContrastPair text(String name, Color what, Color on) =>
      (name: name, what: what, on: on, min: textContrast);
  ContrastPair control(String name, Color what, Color on) =>
      (name: name, what: what, on: on, min: controlContrast);
  return [
    text('onSurface / surface', s.onSurface, s.surface),
    text('onSurface / page', s.onSurface, c.page),
    text('onSurface / gridStripe', s.onSurface, c.gridStripe),
    text('onSurface / gridHeader', s.onSurface, gridHeader),
    text(
      'onSurface / surfaceContainerHighest',
      s.onSurface,
      s.surfaceContainerHighest,
    ),
    text('onSurfaceVariant / surface', s.onSurfaceVariant, s.surface),
    text('onSurfaceVariant / page', s.onSurfaceVariant, c.page),
    text('onSurfaceVariant / gridStripe', s.onSurfaceVariant, c.gridStripe),
    text('onSurfaceVariant / gridHeader', s.onSurfaceVariant, gridHeader),
    text('onSurface / selection (primaryContainer)', s.onSurface, selection),
    text('fieldHint (підказка в полі) / surface', c.fieldHint, s.surface),
    text('gridHeaderText / gridHeader', c.gridHeaderText, gridHeader),
    text('onPrimary / primary (кнопка)', s.onPrimary, s.primary),
    text('primary / surface (посилання)', s.primary, s.surface),
    text('grandTotal («Всього») / surface', c.grandTotal, s.surface),
    text(
      'onPrimaryContainer / primaryContainer',
      s.onPrimaryContainer,
      s.primaryContainer,
    ),
    text(
      'onSecondaryContainer / secondaryContainer (рядок підсумку)',
      s.onSecondaryContainer,
      s.secondaryContainer,
    ),
    text(
      'onTertiaryContainer / tertiaryContainer',
      s.onTertiaryContainer,
      s.tertiaryContainer,
    ),
    text(
      'onTertiary / tertiary (знайдене пошуком у вибраному рядку)',
      s.onTertiary,
      s.tertiary,
    ),
    text('error / surface (від\'ємне, помилка поля)', s.error, s.surface),
    text('error / gridStripe', s.error, c.gridStripe),
    text(
      'onErrorContainer / errorContainer',
      s.onErrorContainer,
      s.errorContainer,
    ),
    text('success / surface (проведено)', t.success, s.surface),
    text('success / gridStripe', t.success, c.gridStripe),
    text(
      'onSuccessContainer / successContainer',
      t.onSuccessContainer,
      t.successContainer,
    ),
    text('warning / surface (увага)', t.warning, s.surface),
    text('warning / gridStripe', t.warning, c.gridStripe),
    text(
      'onWarningContainer / warningContainer',
      t.onWarningContainer,
      t.warningContainer,
    ),
    text('tertiary / surface (очікує)', s.tertiary, s.surface),
    text('debit / surface', c.debit, s.surface),
    text('credit / surface', c.credit, s.surface),
    text('debit / gridStripe', c.debit, c.gridStripe),
    text('credit / gridStripe', c.credit, c.gridStripe),
    text('debit / selection', c.debit, selection),
    text('credit / selection', c.credit, selection),
    text('deletedRowText / surface', c.deletedRowText, s.surface),
    text('deletedRowText / gridStripe', c.deletedRowText, c.gridStripe),
    text(
      'onInverseSurface / inverseSurface (снекбар)',
      s.onInverseSurface,
      s.inverseSurface,
    ),
    text('onTooltip / tooltip', c.onTooltip, c.tooltip),
    // The icon of an AI assistant button on its fill is held to the text
    // threshold, because the mark is the only name of the button.
    text('onAiMark / aiMark (позначка ШІ)', c.onAiMark, c.aiMark),
    text('navForeground / navBackground', c.navForeground, c.navBackground),
    text('navBrand / navBackground', c.navBrand, c.navBackground),
    if (navEnd != null) ...[
      text('navForeground / navBackgroundEnd', c.navForeground, navEnd),
      text('navBrand / navBackgroundEnd', c.navBrand, navEnd),
    ],
    if (navLit != null) ...[
      text('navForeground / navGlow (світло меню)', c.navForeground, navLit),
      text('navBrand / navGlow (світло меню)', c.navBrand, navLit),
    ],
    // The check mark of the logo is its first letter, so it is held to the
    // text threshold.
    if (c.navBrandTick case final tick?)
      text('navBrandTick / navBackground', tick, c.navBackground),
    if (c.surfaceBrand case final brand?)
      text('surfaceBrand / surface', brand, s.surface),
    if (c.surfaceBrandTick case final tick?)
      text('surfaceBrandTick / surface', tick, s.surface),
    for (final a in AccountingArea.values)
      text(
        'navSelectedForeground / вибраний пункт: ${areaNames[a]}',
        c.navSelectedForeground,
        c.navSelectedFill(_section(a)),
      ),
    text('onSurface / fieldReadOnlyFill', s.onSurface, c.fieldReadOnlyFill),
    text('onSurface / overlay (список під полем)', s.onSurface, c.overlay),
    text('onSurfaceVariant / overlay', s.onSurfaceVariant, c.overlay),
    text('primary / overlay («Створити»)', s.primary, c.overlay),
    text('fieldHint (підказка в полі) / dialog', c.fieldHint, dialog),
    text('primary / dialog (посилання)', s.primary, dialog),
    text('focusRing / surface (підпис поля у фокусі)', c.focusRing, s.surface),
    text('focusRing / page (підпис поля у фокусі)', c.focusRing, c.page),
    text('focusRing / dialog (підпис поля у фокусі)', c.focusRing, dialog),
    text('error / dialog (помилка поля)', s.error, dialog),
    text('tertiary / dialog (попередження під полем)', s.tertiary, dialog),
    text('success / dialog', t.success, dialog),
    text('warning / dialog', t.warning, dialog),
    control(
      'navMuted / navBackground (розділ не використовується)',
      c.navMuted,
      c.navBackground,
    ),
    if (navEnd != null)
      control(
        'navMuted / navBackgroundEnd (розділ не використовується)',
        c.navMuted,
        navEnd,
      ),
    control('outline / surface (рамка поля)', s.outline, s.surface),
    control('outline / page', s.outline, c.page),
    control('outline / dialog (рамка поля в діалозі)', s.outline, dialog),
    control('fieldRequiredEmpty / dialog', c.fieldRequiredEmpty, dialog),
    control(
      'focusRing / selection (курсор, смуга рядка)',
      c.focusRing,
      selection,
    ),
    control(
      'tertiary / selection (знайдене пошуком у вибраному рядку)',
      s.tertiary,
      selection,
    ),
    control('primary / surface (кнопка на тлі)', s.primary, s.surface),
    control('primary / page', s.primary, c.page),
    control('fieldRequiredEmpty / surface', c.fieldRequiredEmpty, s.surface),
    control('error / surface (рамка помилки)', s.error, s.surface),
    control('favourite (зірка) / surface', t.favourite, s.surface),
    for (final a in AccountingArea.values) ...[
      control(
        'accent ${areaNames[a]} / navBackground',
        c.accentOf(a)!,
        c.navBackground,
      ),
      control(
        'pageAccent ${areaNames[a]} / topBar',
        c.pageAccentOf(a)!,
        c.topBarBackground,
      ),
    ],
    if (c.navSelectedBar != null)
      for (final a in AccountingArea.values)
        control(
          'navSelectedBar / вибраний пункт: ${areaNames[a]}',
          c.navSelectedBarOf(_section(a))!,
          c.navSelectedFill(_section(a)),
        ),
    for (final (i, series) in c.chartSeries.indexed)
      control('chartSeries ${_seriesNames[i]} / surface', series, s.surface),
    control('aiMark / topBar (кнопка ШІ)', c.aiMark, c.topBarBackground),
    control(
      'aiMark / surface (позначка в заголовку панелі)',
      c.aiMark,
      s.surface,
    ),
  ];
}

/// The pairs of [spec] below their threshold, one line each: the theme,
/// the pair, both colours and the ratio.
List<String> contrastFailures(DsThemeSpec spec) => [
  for (final p in contrastPairs(spec))
    if (contrast(p.what, p.on) < p.min)
      '«${spec.label}»: ${p.name} — ${hex(p.what)} на ${hex(p.on)}: '
          '${ratio(contrast(p.what, p.on))} < ${ratio(p.min)}',
];

/// `#RRGGBB` (`#AARRGGBB` for a translucent colour).
String hex(Color c) {
  String two(double v) =>
      (v * 255).round().toRadixString(16).padLeft(2, '0').toUpperCase();
  final rgb = '${two(c.r)}${two(c.g)}${two(c.b)}';
  return c.a < 1 ? '#${two(c.a)}$rgb' : '#$rgb';
}

/// A ratio as the documentation writes it: «4,83».
String ratio(double v) => v.toStringAsFixed(2).replaceAll('.', ',');

/// The table test/core/theme/themes-contrast.md for [themes].
String contrastTable(List<DsThemeSpec> themes) {
  final b = StringBuffer()
    ..writeln('# Контраст тем інтерфейсу')
    ..writeln()
    ..writeln(
      '> Згенеровано тестом `engine/app/test/core/theme/theme_contrast_test.dart` '
      '(`THEMES_UPDATE=1 flutter test test/core/theme/'
      'theme_contrast_test.dart`); не правити руками.',
    )
    ..writeln()
    ..writeln(
      'Пороги WCAG 2.2 AA: текст — 4,5 : 1 (SC 1.4.3), рамки полів, рамка '
      'фокуса, значки й смуги — 3 : 1 (SC 1.4.11). Великого тексту в '
      'клієнті немає. Колір, що лежить на іншому з прозорістю, спершу '
      'накладено на тло. Пару нижче порога тест не пропускає.',
    )
    ..writeln()
    ..writeln(
      '| Пара (колір / тло) | Поріг | '
      '${themes.map((t) => t.label).join(' | ')} |',
    )
    ..writeln('|---|---|${themes.map((_) => '---|').join()}');
  final pairs = [for (final t in themes) contrastPairs(t)];
  final names = <String>[
    for (final p in pairs.first) p.name,
    for (final list in pairs.skip(1))
      for (final p in list)
        if (!pairs.first.any((q) => q.name == p.name)) p.name,
  ];
  for (final name in names) {
    final cells = <String>[];
    double? min;
    for (final list in pairs) {
      final p = list.where((p) => p.name == name).firstOrNull;
      if (p == null) {
        cells.add('—');
        continue;
      }
      min = p.min;
      final r = contrast(p.what, p.on);
      cells.add('${ratio(r)}${r < p.min ? ' **✗**' : ''}');
    }
    b.writeln('| $name | ${ratio(min!)} | ${cells.join(' | ')} |');
  }
  return b.toString();
}
