// The right button opens a menu on press, only through `MenuClick`
// (`core/ui/input_mode/menu_click/`). A `GestureDetector` with
// `onSecondaryTapUp` opens it on release: in a browser on a Mac the release
// arrives only after the browser's own menu closes, far from the press, so the
// app's menu opens late or never («наше після, й то не завжди»). It also misses
// Ctrl+click on a Mac. So, apart from `MenuClick`, `lib/` has no
// `onSecondaryTap…` / `onSecondaryLongPress…` handler and no recognizer of the
// secondary button.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

const _home = 'lib/core/ui/input_mode/menu_click/menu_click.dart';

final _secondary = RegExp(
  r'(?:[(,]\s*|\.\.)(onSecondary(?:Tap|LongPress)\w*)\s*(?::(?!:)|=(?!=))',
);

List<Violation> _violations(String path, String src) {
  final code = blankCommentsAndStrings(src);
  return [
    for (final m in _secondary.allMatches(code))
      Violation(
        path,
        lineOf(code, m.start + m[0]!.indexOf(m[1]!)),
        '${m[1]} — меню правою кнопкою відкривається на відпусканні й не '
        'бере Ctrl+клік Mac. Меню правою кнопкою лише через MenuClick '
        '(core/ui/input_mode/menu_click/, U48)',
      ),
  ];
}

void main() {
  test('a menu of the right button under lib/ is MenuClick', () {
    final found = [
      for (final (path, src) in libSources())
        if (path != _home) ..._violations(path, src),
    ];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner: the handlers and the cascades of the secondary button '
      'fail, MenuClick and the text pass', () {
    List<int> lines(String src) => [
      for (final v in _violations('x.dart', src)) v.line,
    ];
    expect(lines('GestureDetector(onSecondaryTapUp: m, child: c)'), [1]);
    expect(lines('x;\nGestureDetector(\n  onSecondaryTap: m,\n)'), [3]);
    expect(lines('InkWell(onTap: t, onSecondaryTapDown: m)'), [1]);
    expect(lines('GestureDetector(onSecondaryLongPress: m)'), [1]);
    expect(lines('TapGestureRecognizer()..onSecondaryTapUp = m'), [1]);
    expect(lines('MenuClick(onMenu: m, child: c)'), isEmpty);
    expect(lines('// GestureDetector(onSecondaryTapUp: m)'), isEmpty);
    expect(lines("Text('onSecondaryTapUp: m')"), isEmpty);
    expect(lines('final GestureTapCallback? onSecondaryTap;'), isEmpty);
    expect(lines('Foo({this.onSecondaryTap, super.key})'), isEmpty);
    expect(lines('if (r.onSecondaryTap == null) {}'), isEmpty);
  });
}
