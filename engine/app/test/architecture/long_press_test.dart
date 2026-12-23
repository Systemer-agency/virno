// A long press belongs to a finger or a pen, never to the mouse. A long-press
// recognizer that accepts the mouse swallows a slow click: a table part card
// held down for half a second does not expand, and a matrix or report cell does
// not select or drill down. Asking for a long press only in the layout's touch
// mode would miss the first finger after the mouse on a touch laptop. So the
// only long press in `lib/` is `FingerLongPress`
// (`core/ui/input_mode/finger_long_press/`, a `GestureDetector` whose
// `supportedDevices` are the finger and the pen).
//
// The rule looks at every `onLongPress…:` argument, not at a list of widgets (a
// list would miss `TextButton.icon`, `CupertinoButton` and the like). The call
// that receives the argument passes if:
// - it says `supportedDevices:` (`GestureDetector`);
// - it is a widget of `lib/` (`FingerLongPress`, `RowCard`), whose own source
//   the same rule checks;
// - it is `Semantics`: a screen reader action, not a pointer.
// Any other call (`InkWell`, the buttons, `ListTile`, chips) cannot limit the
// devices, so `FingerLongPress` goes inside it. Every
// `LongPressGestureRecognizer` (a call or a `.new` tear-off) must say
// `supportedDevices:` too.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Calls that take an `onLongPress…` and are no pointer.
const _notPointers = {'Semantics'};

final _longPressArg = RegExp(r'[(,]\s*(onLongPress\w*)\s*:(?!:)');
final _classDecl = RegExp(r'\bclass\s+([A-Za-z_]\w*)');

/// The `(` of the call whose argument list holds [at], or `null` when
/// [at] lies in a list, a set or a map literal first.
int? _openOf(String code, int at) {
  var depth = 0;
  for (var i = at - 1; i >= 0; i--) {
    final c = code[i];
    if (c == ')' || c == ']' || c == '}') depth++;
    if (c == '(' || c == '[' || c == '{') {
      if (depth == 0) return c == '(' ? i : null;
      depth--;
    }
  }
  return null;
}

/// The name called at [open]: `GestureDetector`, `TextButton.icon`,
/// `IconButton.filled` (type arguments skipped); `null` for no name.
String? _calleeAt(String code, int open) {
  var i = open - 1;
  while (i >= 0 && code[i].trim().isEmpty) {
    i--;
  }
  if (i >= 0 && code[i] == '>') {
    var depth = 0;
    for (; i >= 0; i--) {
      if (code[i] == '>') depth++;
      if (code[i] == '<' && --depth == 0) break;
    }
    i--;
    while (i >= 0 && code[i].trim().isEmpty) {
      i--;
    }
  }
  final end = i + 1;
  while (i >= 0 && RegExp(r'[\w.$]').hasMatch(code[i])) {
    i--;
  }
  final name = code.substring(i + 1, end);
  return name.isEmpty ? null : name;
}

/// Violations in [src] as `file:line: …`; [ours] are the classes declared in
/// `lib/`.
List<Violation> _violations(String path, String src, Set<String> ours) {
  final code = blankCommentsAndStrings(src);
  final found = <Violation>[];
  for (final m in _longPressArg.allMatches(code)) {
    final arg = m.start + m[0]!.indexOf(m[1]!);
    final open = _openOf(code, arg);
    if (open == null) continue;
    final callee = _calleeAt(code, open);
    if (callee == null) continue;
    final type = callee.split('.').first;
    // A method or a function: what it builds is checked where it is built.
    if (!RegExp(r'^_?[A-Z]').hasMatch(type)) continue;
    if (ours.contains(type) || _notPointers.contains(type)) continue;
    if (namedArgsAt(code, open).containsKey('supportedDevices')) continue;
    found.add(
      Violation(
        path,
        lineOf(code, arg),
        '$callee(${m[1]}: …) — довгий натиск для будь-якого пристрою: '
        'повільне клацання миші перестає бути клацанням. Довгий натиск '
        'лише через FingerLongPress (усередині $callee)',
      ),
    );
  }
  for (final (at, open) in callsOf(code, 'LongPressGestureRecognizer')) {
    if (namedArgsAt(code, open).containsKey('supportedDevices')) continue;
    found.add(
      Violation(
        path,
        lineOf(code, at),
        'LongPressGestureRecognizer без supportedDevices: його бере й миша '
        '— довгий натиск лише через FingerLongPress',
      ),
    );
  }
  for (final m in RegExp(
    r'\bLongPressGestureRecognizer\.new\b',
  ).allMatches(code)) {
    found.add(
      Violation(
        path,
        lineOf(code, m.start),
        'LongPressGestureRecognizer.new: без supportedDevices його бере й '
        'миша — довгий натиск лише через FingerLongPress',
      ),
    );
  }
  return found;
}

/// The classes declared in [sources].
Set<String> _classesOf(Iterable<(String, String)> sources) => {
  for (final (_, src) in sources)
    for (final m in _classDecl.allMatches(blankCommentsAndStrings(src))) m[1]!,
};

void main() {
  test('a long press under lib/ is a finger\'s: FingerLongPress', () {
    final sources = libSources().toList();
    final ours = _classesOf(sources);
    expect(ours, containsAll(['FingerLongPress', 'RowCard']));
    final found = [
      for (final (path, src) in sources) ..._violations(path, src, ours),
    ];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner: supportedDevices passes, a long press without it or '
      'in a widget that cannot say it does not', () {
    const ours = {'FingerLongPress', 'RowCard'};
    List<int> lines(String src) => [
      for (final v in _violations('x.dart', src, ours)) v.line,
    ];
    expect(lines('GestureDetector(onLongPress: m, child: c)'), [1]);
    expect(lines('x;\nGestureDetector(\n  onLongPressStart: m,\n)'), [3]);
    expect(lines('InkWell(onTap: t, onLongPress: m)'), [1]);
    // The named constructors and the widgets of no list.
    expect(lines('TextButton.icon(onPressed: p, onLongPress: m)'), [1]);
    expect(lines('IconButton.filled(onLongPress: m, icon: i)'), [1]);
    expect(lines('CupertinoButton(onLongPress: m, child: c)'), [1]);
    expect(lines('RawMaterialButton(onLongPress: m)'), [1]);
    expect(lines('Foo<int>(onLongPressUp: m)'), [1]);
    expect(lines('LongPressGestureRecognizer()'), [1]);
    expect(lines('final f = LongPressGestureRecognizer.new;'), [1]);
    expect(
      lines(
        'GestureDetector(supportedDevices: FingerLongPress.devices, '
        'onLongPressStart: m)',
      ),
      isEmpty,
    );
    expect(lines('LongPressGestureRecognizer(supportedDevices: {k})'), isEmpty);
    expect(lines('FingerLongPress(onLongPressStart: m, child: c)'), isEmpty);
    expect(lines('RowCard(onTap: t, onLongPressStart: m)'), isEmpty);
    expect(lines('Semantics(onLongPress: m, child: c)'), isEmpty);
    expect(lines('GestureDetector(onTap: t, child: c)'), isEmpty);
    expect(lines('// GestureDetector(onLongPress: m)'), isEmpty);
    expect(lines("Text('GestureDetector(onLongPress: m)')"), isEmpty);
    // Not an argument: a field, a parameter, a ternary.
    expect(lines('final GestureLongPressCallback? onLongPress;'), isEmpty);
    expect(lines('Foo({this.onLongPress, super.key})'), isEmpty);
    expect(lines('f(a ? onLongPress : null)'), isEmpty);
    // A handler of a nested widget is not the detector's.
    expect(
      lines('GestureDetector(onTap: t, child: RowCard(onLongPressStart: m))'),
      isEmpty,
    );
    expect(lines('GestureDetector(onTap: t, child: InkWell(onLongPress: m))'), [
      1,
    ]);
  });
}
