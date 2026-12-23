// Architecture guard for the themes («Як це перевіряється»): a corner radius, a
// shadow height and a font weight are tokens of the design system, so a theme
// can change them in one place. A screen that writes its own number fails here,
// with the file, the line and the token to use instead; a radius is the theme's
// (`DsShape.of(context)`), not the constant of the default (`DsRadius`).
//
// The numbers live in the design system and the theme; the paper sheet of the
// print preview keeps its own (print does not follow the theme).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Homes of the look: the design system and the theme built from it.
const _homes = ['lib/core/ui/ds/', 'lib/core/theme/'];

/// Print: the sheet of the report preview, black on white regardless of the
/// theme (`DsPaper`).
const _print = ['lib/features/reports/report_viewer_page/report_print.dart'];

/// A value that starts with a number: `4`, `4.0`, `.5`, `-1`.
final _numeric = RegExp(r'^\s*-?(\d|\.\d)');

/// Where the radii of the default «chek chek» may be constants: the tokens, the
/// themes and the theme built from them.
const _radiusHomes = [
  'lib/core/ui/ds/tokens/',
  'lib/core/ui/ds/themes/',
  'lib/core/theme/',
];

/// A radius of the default «chek chek» taken as a constant (`DsRadius.bar`,
/// used for the grip of a divider and a progress bar, is the same in every
/// theme).
final _modernRadius = RegExp(
  r'(?<![\w.])DsRadius\.(control|card|dialog|navItem)\b',
);

/// A font weight written by hand: `FontWeight.w600`, `FontWeight.bold`,
/// `FontWeight.normal`.
final _fontWeight = RegExp(r'(?<![\w.])FontWeight\.(w\d00|bold|normal)\b');

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, lineOf(src, offset), message));

  if (!_radiusHomes.any(path.startsWith)) {
    for (final m in _modernRadius.allMatches(src)) {
      final name = m[1]!;
      report(
        m.start,
        'DsRadius.$name: the radius of the default theme, not of the theme — '
        'DsShape.of(context).radius${name[0].toUpperCase()}${name.substring(1)}',
      );
    }
  }
  if (_homes.any(path.startsWith) || _print.contains(path)) return found;

  for (final call in ['Radius.circular', 'BorderRadius.circular']) {
    for (final (at, open) in callsOf(src, call)) {
      final arg = src.substring(open + 1, closingOf(src, open));
      if (_numeric.hasMatch(arg)) {
        report(
          at,
          '$call(${arg.trim()}): a radius is a token of the theme — '
          'DsShape.of(context).radiusControl (field, button), .radiusCard, '
          '.radiusDialog, .radiusNavItem, or DsRadius.bar',
        );
      }
    }
  }

  for (final m in RegExp(r'\belevation\s*:').allMatches(src)) {
    final value = valueAfter(src, m.end - 1);
    if (_numeric.hasMatch(value)) {
      report(
        m.start,
        'elevation: $value: a shadow is a token of the theme — '
        'DsShape.of(context).elevationMenu, .elevationCard, '
        '.elevationDialog, or a component of ds/',
      );
    }
  }

  for (final m in _fontWeight.allMatches(src)) {
    report(
      m.start,
      'FontWeight.${m[1]}: a weight is a token — DsFontWeight.strong '
      '(DsText.strong, .strong), .medium or .regular',
    );
  }

  return found;
}

void main() {
  group('scanner', () {
    // The scanner itself: what it must and must not report.
    List<String> messages(String code, [String path = 'lib/features/x.dart']) =>
        [for (final v in scan(path, code)) v.message];

    test('reports a numeric radius, not a token or a variable', () {
      expect(
        messages('''
          BoxDecoration(borderRadius: BorderRadius.circular(4));
          RoundedRectangleBorder(borderRadius: BorderRadius.circular(6.0));
          BorderRadius.all(Radius.circular(8));
          BorderRadius.only(topLeft: const Radius.circular(.5));
          BorderRadius.circular(DsShape.of(context).radiusControl);
          BorderRadius.all(Radius.circular(DsRadius.bar));
          BorderRadius.circular(radius);
          BorderRadius.circular(r / 2);'''),
        [
          contains('Radius.circular(8)'),
          contains('Radius.circular(.5)'),
          contains('BorderRadius.circular(4)'),
          contains('BorderRadius.circular(6.0)'),
        ],
      );
    });

    test('reports a numeric elevation, not a token', () {
      expect(
        messages('''
          Material(elevation: 8, child: c);
          Card(elevation: 0, child: c);
          Dialog(elevation: DsShape.of(context).elevationCard, child: c);
          Material(elevation: e, child: c);'''),
        [contains('elevation: 8'), contains('elevation: 0')],
      );
    });

    test('reports a font weight by hand, not a token', () {
      expect(
        messages('''
          const TextStyle(fontWeight: FontWeight.w600);
          TextStyle(fontWeight: bold ? FontWeight.w700 : FontWeight.normal);
          t.copyWith(fontWeight: FontWeight.bold);
          const TextStyle(fontWeight: DsFontWeight.strong);
          DsText.body(context).strong;
          FontWeight.lerp(a, b, t);'''),
        [
          contains('FontWeight.w600'),
          contains('FontWeight.w700'),
          contains('FontWeight.normal'),
          contains('FontWeight.bold'),
        ],
      );
    });

    test('ignores comments, strings, the design system, the theme and '
        'print', () {
      const code = '''
        // BorderRadius.circular(4), elevation: 8, FontWeight.w600
        final s = 'Radius.circular(4) elevation: 8 FontWeight.bold';
        final b = MyBorderRadius.circular(4);
        ''';
      expect(messages(code), isEmpty);
      const raw = '''
        BorderRadius.circular(4);
        Material(elevation: 8);
        const TextStyle(fontWeight: FontWeight.w600);''';
      for (final home in [
        'lib/core/ui/ds/fields/dropdown_field/dropdown_field.dart',
        'lib/core/theme/app_theme.dart',
        'lib/features/reports/report_viewer_page/report_print.dart',
      ]) {
        expect(messages(raw, home), isEmpty, reason: home);
      }
      expect(messages(raw, 'lib/features/reports/report_table.dart'), [
        contains('BorderRadius.circular(4)'),
        contains('elevation: 8'),
        contains('FontWeight.w600'),
      ]);
    });

    test(
      'reports a radius of the default theme taken as a constant, also in the '
      'design system; not in the tokens, the themes and the theme',
      () {
        const code = '''
          BorderRadius.circular(DsRadius.control);
          Radius.circular(DsRadius.navItem);
          BorderRadius.circular(DsRadius.bar);
          BorderRadius.circular(DsShape.of(context).radiusCard);
          MyDsRadius.card;''';
        for (final path in [
          'lib/features/x.dart',
          'lib/core/ui/ds/fields/value_field/value_field.dart',
        ]) {
          expect(messages(code, path), [
            contains('DsShape.of(context).radiusControl'),
            contains('DsShape.of(context).radiusNavItem'),
          ], reason: path);
        }
        for (final home in [
          'lib/core/ui/ds/tokens/ds_shape.dart',
          'lib/core/ui/ds/themes/modern.dart',
          'lib/core/theme/app_theme.dart',
        ]) {
          expect(messages(code, home), isEmpty, reason: home);
        }
      },
    );
  });

  test('radii, shadows and font weights come from the design system', () {
    final violations = [
      for (final (path, source) in libSources()) ...scan(path, source),
    ];
    if (violations.isNotEmpty) {
      fail(
        'Radii, shadows and font weights are tokens of lib/core/ui/ds/:\n'
        '${violations.join('\n')}',
      );
    }
  });
}
