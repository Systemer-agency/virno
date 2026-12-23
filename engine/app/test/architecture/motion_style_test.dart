// Architecture guard for motion (smooth, not fast): every motion of the
// interface takes its duration from `DsDuration` and its curve from `DsMotion`
// (lib/core/ui/ds/tokens/ds_tokens.dart), through `DsMotion.of(context, …)`, so
// that it takes no time when the system asks for no animations. A feature that
// writes its own motion curve or duration fails here with the file, the line
// and the token to use.
//
// Timers are not motion: `Timer(Duration(…))` for a search or a pause stays
// allowed (the pause of a search is `DsDuration.searchDebounce`).
//
// Like the other guards, the scanner reads the source with comments and string
// contents blanked out (source_scanner.dart).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The design-system home: the only place that writes durations of motion
/// and curves.
const _dsDir = 'lib/core/ui/ds/';

/// Curves written inline: a Flutter curve, a custom cubic, Material's easings.
final _curve = RegExp(
  r'(?<![\w.])(Curves\.|Easing\.|Cubic\s*\(|ThreePointCubic\s*\(|FlippedCurve\s*\()',
);

/// The hidden default duration of Material's implicit animations.
final _themeDuration = RegExp(r'(?<![\w.])kThemeAnimationDuration\b');

/// Widgets and objects that move: their `duration:` and `reverseDuration:`
/// are the duration of a motion.
const _motionCalls = [
  'AnimatedAlign',
  'AnimatedContainer',
  'AnimatedCrossFade',
  'AnimatedDefaultTextStyle',
  'AnimatedFractionallySizedBox',
  'AnimatedList',
  'AnimatedOpacity',
  'AnimatedPadding',
  'AnimatedPhysicalModel',
  'AnimatedPositioned',
  'AnimatedPositionedDirectional',
  'AnimatedRotation',
  'AnimatedScale',
  'AnimatedSize',
  'AnimatedSlide',
  'AnimatedSwitcher',
  'AnimatedTheme',
  'AnimationController',
  'SliverAnimatedList',
  'TweenAnimationBuilder',
];

/// Methods that move: a scroll to a target, a tab, a page of a pager, an
/// item of an animated list.
final _motionMethod = RegExp(
  r'\.(animateTo|ensureVisible|animateToPage|nextPage|previousPage|insertItem|removeItem|insertAllItems|removeAllItems)\s*(<[^()]*?>)?\s*\(',
);

/// The arguments of a motion call that carry a duration.
const _durationArgs = ['duration', 'reverseDuration'];

/// A duration written as a literal: `Duration(milliseconds: 200)`.
final _literal = RegExp(r'(?<![\w.])Duration\s*\(');

/// A route or a page transition that names its durations itself.
final _transitionGetter = RegExp(
  r'Duration\s+get\s+(transitionDuration|reverseTransitionDuration)\s*=>\s*([^;]*);',
);

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  if (path.startsWith(_dsDir)) return const [];
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, lineOf(src, offset), message));

  // Names that this file binds to a literal duration: passing
  // `static const fade = Duration(milliseconds: 200)` to a motion counts as a
  // literal too.
  final literalNames = {
    for (final m in RegExp(
      r'\b([A-Za-z_]\w*)\s*=\s*(const\s+)?Duration\s*\(',
    ).allMatches(src))
      m[1]!,
  };
  bool literalValue(String value) {
    final v = value.replaceFirst(RegExp(r'^const\s+'), '');
    if (_literal.hasMatch(v)) return true;
    if (!RegExp(r'^[\w.]+$').hasMatch(v)) return false;
    return literalNames.contains(v.split('.').last);
  }

  void checkArgs(int open, String what) {
    final args = namedArgsAt(src, open);
    for (final name in _durationArgs) {
      final arg = args[name];
      if (arg == null || !literalValue(arg.value)) continue;
      report(
        arg.start,
        '$name of $what written in place: take a token of DsDuration '
        'through DsMotion.of(context, DsDuration.…)',
      );
    }
  }

  for (final m in _curve.allMatches(src)) {
    report(
      m.start,
      'a curve outside the design system: take DsMotion.standard / enter / '
      'exit / exitReverse (or add a token to ds_tokens.dart)',
    );
  }
  for (final m in _themeDuration.allMatches(src)) {
    report(
      m.start,
      'kThemeAnimationDuration outside the design system: take a token of '
      'DsDuration',
    );
  }
  for (final call in _motionCalls) {
    for (final (_, open) in callsOf(src, call)) {
      checkArgs(open, call);
    }
  }
  for (final m in _motionMethod.allMatches(src)) {
    checkArgs(m.end - 1, '.${m[1]}');
  }
  for (final m in _transitionGetter.allMatches(src)) {
    if (!literalValue(m[2]!.trim())) continue;
    report(
      m.start,
      '${m[1]} written in place: take DsDuration.pageOpen / pageClose or a '
      'token of its own',
    );
  }
  return found;
}

void main() {
  test('motion takes its durations and curves from the design system '
      '(DsDuration, DsMotion)', () {
    final sources = libSources().toList();
    expect(sources, isNotEmpty);
    final found = [for (final (p, s) in sources) ...scan(p, s)];
    expect(
      found.map((v) => '$v'),
      isEmpty,
      reason:
          'Durations and curves of motion live in '
          'lib/core/ui/ds/tokens/ds_tokens.dart (design-system.md, «Рух»)',
    );
  });

  test('the scanner finds curves and durations written in place', () {
    const source = '''
class A {
  static const fade = Duration(milliseconds: 200);
  Widget build(BuildContext context) => AnimatedContainer(
    duration: const Duration(milliseconds: 200),
    curve: Curves.easeOut,
    child: AnimatedSwitcher(duration: fade, child: x),
  );
  void go() {
    Scrollable.ensureVisible(ctx, duration: Duration(milliseconds: 300));
    _scroll.animateTo(0, duration: A.fade, curve: Cubic(0.2, 0, 0, 1));
    final c = AnimationController(vsync: this, duration: kThemeAnimationDuration);
  }
  @override
  Duration get transitionDuration => const Duration(milliseconds: 220);
}
''';
    expect(scan('lib/features/x.dart', source).map((v) => '$v'), [
      'lib/features/x.dart:5: a curve outside the design system: take '
          'DsMotion.standard / enter / exit / exitReverse (or add a token to '
          'ds_tokens.dart)',
      'lib/features/x.dart:10: a curve outside the design system: take '
          'DsMotion.standard / enter / exit / exitReverse (or add a token to '
          'ds_tokens.dart)',
      'lib/features/x.dart:11: kThemeAnimationDuration outside the design '
          'system: take a token of DsDuration',
      'lib/features/x.dart:4: duration of AnimatedContainer written in '
          'place: take a token of DsDuration through DsMotion.of(context, '
          'DsDuration.…)',
      'lib/features/x.dart:6: duration of AnimatedSwitcher written in '
          'place: take a token of DsDuration through DsMotion.of(context, '
          'DsDuration.…)',
      'lib/features/x.dart:9: duration of .ensureVisible written in place: '
          'take a token of DsDuration through DsMotion.of(context, '
          'DsDuration.…)',
      'lib/features/x.dart:10: duration of .animateTo written in place: '
          'take a token of DsDuration through DsMotion.of(context, '
          'DsDuration.…)',
      'lib/features/x.dart:14: transitionDuration written in place: take '
          'DsDuration.pageOpen / pageClose or a token of its own',
    ]);
  });

  test('the scanner lets tokens, timers, comments and the system through', () {
    const source = '''
// Curves.easeOut in a comment, Duration(milliseconds: 1) too.
class A {
  static const litFor = DsDuration.highlightHold;
  Widget build(BuildContext context) => AnimatedContainer(
    duration: DsMotion.of(context, DsDuration.expand),
    curve: DsMotion.standard,
    child: Text('Curves.linear'),
  );
  void go() {
    _debounce = Timer(const Duration(milliseconds: 250), _reload);
    _t = Timer(litFor, _off);
    Scrollable.ensureVisible(ctx, alignment: 0.5);
    _scroll.animateTo(0, duration: DsMotion.of(context, DsDuration.scroll));
    record(duration: const Duration(milliseconds: 5));
  }
  @override
  Duration get transitionDuration => DsDuration.pageOpen;
}
''';
    expect(scan('lib/features/x.dart', source), isEmpty);
    expect(
      scan(
        'lib/core/ui/ds/tokens/ds_tokens.dart',
        'const c = Cubic(0.2, 0, 0, 1);',
      ),
      isEmpty,
    );
  });
}
