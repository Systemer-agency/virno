// Architecture guard for hover (as little as possible happens under the mouse).
// What the interface does on hover and press is a single rule, set in the theme
// (`lib/core/theme/`) and the tokens of the design system (`DsHover`,
// `DsDuration.tooltipWait`), not screen by screen:
// - no screen paints its own hover, press or ripple: `hoverColor:`,
//   `highlightColor:`, `splashColor:`, `splashFactory:` and Material's ink
//   factories (`InkRipple`, `InkSplash`, `InkSparkle`) appear only in the
//   design system;
// - an InkWell's `overlayColor:` or `hoverDuration:` takes a `DsHover` token
//   (`DsHover.navItem`, `DsHover.none`, `DsHover.fade`);
// - no tooltip has its own wait time (`waitDuration:`): every tooltip waits for
//   the theme's `DsDuration.tooltipWait`.
//
// Like the other guards, the scanner reads the source with comments and string
// contents blanked out (source_scanner.dart).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Where the rule lives: the design system and the theme.
const _homes = ['lib/core/ui/ds/', 'lib/core/theme/'];

/// Named arguments a screen never writes: the colours of a hover and of a
/// press, the wave, the wait of a tooltip.
final _banned = RegExp(
  r'(?<![\w.])(hoverColor|highlightColor|splashColor|splashFactory|waitDuration)\s*:',
);

/// The ink factories of Material.
final _waves = RegExp(r'(?<![\w.])(InkRipple|InkSplash|InkSparkle)\b');

/// Named arguments a screen writes only with a token of `DsHover`.
final _fromHover = RegExp(r'(?<![\w.])(overlayColor|hoverDuration)\s*:');

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  if (_homes.any(path.startsWith)) return const [];
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, lineOf(src, offset), message));

  for (final m in _banned.allMatches(src)) {
    report(
      m.start,
      m[1] == 'waitDuration'
          ? 'waitDuration of a tooltip written in place: the theme gives '
                'every tooltip DsDuration.tooltipWait'
          : '${m[1]} outside the design system: the hover and the press are '
                'the theme\'s (DsHover)',
    );
  }
  for (final m in _waves.allMatches(src)) {
    report(m.start, '${m[1]}: no wave of Material (the theme has NoSplash)');
  }
  for (final m in _fromHover.allMatches(src)) {
    final value = valueAfter(src, m.end - 1);
    if (value.startsWith('DsHover.')) continue;
    report(
      m.start,
      '${m[1]} not from DsHover: take DsHover.none / navItem / '
      'fade or add a token to ds_hover.dart',
    );
  }
  return found;
}

void main() {
  test('the hover, the press and the wait of a tooltip come from the theme '
      'and DsHover', () {
    final sources = libSources().toList();
    expect(sources, isNotEmpty);
    final found = [for (final (p, s) in sources) ...scan(p, s)];
    expect(
      found.map((v) => '$v'),
      isEmpty,
      reason:
          'What the interface does under the mouse is one rule: '
          'lib/core/ui/ds/tokens/ds_hover.dart and the theme '
          '(design-system.md, «Наведення»)',
    );
  });

  test('the scanner finds a hover, a wave and a wait written in place', () {
    const source = '''
class A {
  Widget build(BuildContext context) => InkWell(
    hoverColor: Colors.black12,
    overlayColor: WidgetStatePropertyAll(Colors.red),
    hoverDuration: Duration.zero,
    splashFactory: InkRipple.splashFactory,
    child: Tooltip(message: 'x', waitDuration: wait, child: y),
  );
  Widget ok(BuildContext context) => InkWell(
    overlayColor: DsHover.none,
    hoverDuration: DsHover.fade,
    child: y,
  );
}
''';
    expect(scan('lib/features/x.dart', source).map((v) => '$v'), [
      'lib/features/x.dart:3: hoverColor outside the design system: the '
          'hover and the press are the theme\'s (DsHover)',
      'lib/features/x.dart:6: splashFactory outside the design system: the '
          'hover and the press are the theme\'s (DsHover)',
      'lib/features/x.dart:7: waitDuration of a tooltip written in place: '
          'the theme gives every tooltip DsDuration.tooltipWait',
      'lib/features/x.dart:6: InkRipple: no wave of Material (the theme has '
          'NoSplash)',
      'lib/features/x.dart:4: overlayColor not from DsHover: take '
          'DsHover.none / navItem / fade or add a token to ds_hover.dart',
      'lib/features/x.dart:5: hoverDuration not from DsHover: take '
          'DsHover.none / navItem / fade or add a token to ds_hover.dart',
    ]);
    expect(scan('lib/core/ui/ds/x.dart', source), isEmpty);
  });
}
