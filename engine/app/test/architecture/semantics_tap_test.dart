// A gesture without a primary-button tap stays out of the semantics tree.
// `GestureDetector` gives the node it is in the action «tap» for any tap it
// knows, the right button's too, but that action calls only the handlers of the
// primary button: for a right-button menu it does nothing. On the web with the
// semantics tree on (a screen reader, `?semantics=1` of the driver), a click on
// a node with a tap becomes that action and the pointer events of the click are
// dropped, so the press by which a `Listener` of the cell selects would never
// arrive: a click on a cell of a table part or of a timesheet matrix would
// select nothing (`find-typing.js`, the scanner case). So every
// `GestureDetector(…)` under `lib/` with a handler of the right or the middle
// button and none of the primary one says `excludeFromSemantics: true`.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Primary-button tap handlers: with one of them, the node's «tap» action does
/// what a click does.
const _primary = {'onTap', 'onTapDown', 'onTapUp'};

/// Handlers of another button: they create a tap recognizer, so the node gets a
/// «tap», but the action never calls them.
final _otherButton = RegExp(r'^on(Secondary|Tertiary)Tap');

/// `file:line: …` of [src].
List<Violation> _violations(String path, String src) {
  final code = blankCommentsAndStrings(src);
  final found = <Violation>[];
  for (final (at, open) in callsOf(code, 'GestureDetector')) {
    final args = namedArgsAt(code, open);
    if (!args.keys.any(_otherButton.hasMatch)) continue;
    if (args.keys.any(_primary.contains)) continue;
    if (args['excludeFromSemantics']?.value.trim() == 'true') continue;
    found.add(
      Violation(
        path,
        lineOf(code, at),
        'GestureDetector лише з кнопкою миші, яка не основна, без '
        'excludeFromSemantics: true — вузол семантики дістає «tap», що '
        'нічого не робить, і клік у вебі з семантикою губиться',
      ),
    );
  }
  return found;
}

void main() {
  test('a gesture of the right button only gives no «tap» to the semantics '
      'tree', () {
    final found = [
      for (final (path, src) in libSources()) ..._violations(path, src),
    ];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner: a primary tap or excludeFromSemantics passes', () {
    List<int> lines(String src) => [
      for (final v in _violations('x.dart', src)) v.line,
    ];
    expect(lines('GestureDetector(onSecondaryTapUp: m, child: c)'), [1]);
    expect(lines('x;\nGestureDetector(\n  onTertiaryTapDown: m,\n)'), [2]);
    expect(
      lines(
        'GestureDetector(excludeFromSemantics: true, '
        'onSecondaryTapUp: m)',
      ),
      isEmpty,
    );
    expect(lines('GestureDetector(onTap: t, onSecondaryTap: m)'), isEmpty);
    expect(lines('GestureDetector(onDoubleTap: d, child: c)'), isEmpty);
    expect(lines('// GestureDetector(onSecondaryTap: m)'), isEmpty);
    // A handler of a nested widget is not the detector's.
    expect(
      lines('GestureDetector(onTap: t, child: GestureDetector(onTap: u))'),
      isEmpty,
    );
  });
}
