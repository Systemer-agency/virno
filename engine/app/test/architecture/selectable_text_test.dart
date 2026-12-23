// Selectable text in the semantics tree: `SelectableText` is a read-only text
// field there, and the browser shows it as an empty `<textarea>`. Neither a
// script (the driver of the accountant agent) nor a screen reader can read the
// text unless the widget gives it in `semanticsLabel`. So every
// `SelectableText(…)` and `SelectableText.rich(…)` under `lib/` passes its
// `semanticsLabel` (`SelectableText(text, semanticsLabel: text)`).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// `file:line: SelectableText without semanticsLabel` of [src].
List<Violation> _violations(String path, String src) {
  final code = blankCommentsAndStrings(src);
  return [
    for (final name in ['SelectableText', 'SelectableText.rich'])
      for (final (at, open) in callsOf(code, name))
        if (!namedArgsAt(code, open).containsKey('semanticsLabel'))
          Violation(
            path,
            lineOf(code, at),
            '$name без semanticsLabel: у вебі це порожній <textarea> — '
            'додайте semanticsLabel з тим самим текстом',
          ),
  ];
}

void main() {
  test('every SelectableText says its text to the semantics tree', () {
    final found = <Violation>[
      for (final (path, src) in libSources()) ..._violations(path, src),
    ];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner: a label in any form passes, comments and strings do '
      'not count', () {
    List<int> lines(String src) => [
      for (final v in _violations('x.dart', src)) v.line,
    ];
    expect(lines('SelectableText(t, semanticsLabel: t)'), isEmpty);
    expect(
      lines('SelectableText.rich(span, semanticsLabel: span.toPlainText())'),
      isEmpty,
    );
    expect(lines('SelectableText(\n  t,\n  style: s,\n)'), [1]);
    expect(lines('x;\nSelectableText.rich(TextSpan(text: t))'), [2]);
    expect(
      lines('// SelectableText(t)\nfinal s = "SelectableText(t)";'),
      isEmpty,
    );
    // A nested widget's label is not the label of the text.
    expect(lines('SelectableText(t, style: f(semanticsLabel: 1))'), [1]);
  });
}
