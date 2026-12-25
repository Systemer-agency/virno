// Architecture guard for icons: every icon of the interface is one of virno's
// own, from `DsIcons` (lib/core/ui/ds/icons/ds_icons.dart, drawn by
// tool/ui_icons.py). An icon of Material or Cupertino, or a widget of Flutter
// that draws one by itself, fails here with the file and the line.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// An icon of a font that is not ours.
final _foreign = RegExp(r'(?<![\w.])(Icons|CupertinoIcons)\s*\.\s*(\w+)');

/// An icon by its code: only the generated list writes them.
final _byCode = RegExp(r'(?<![\w.])IconData\s*\(');
const _list = 'lib/core/ui/ds/icons/ds_icons.dart';

/// Widgets of Flutter that draw an icon of Material on their own.
const _drawTheirOwn = [
  'BackButton',
  'BackButtonIcon',
  'CloseButton',
  'CloseButtonIcon',
  'DrawerButton',
  'EndDrawerButton',
  'ExpandIcon',
];

List<Violation> scan(String path, String source) {
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String text) =>
      found.add(Violation(path, lineOf(src, offset), text));

  for (final m in _foreign.allMatches(src)) {
    report(m.start, '${m[1]}.${m[2]}: take an icon of DsIcons');
  }
  if (path != _list) {
    for (final m in _byCode.allMatches(src)) {
      report(m.start, 'an icon by its code: add it to DsIcons');
    }
  }
  for (final call in _drawTheirOwn) {
    for (final (start, _) in callsOf(src, call)) {
      report(start, '$call draws an icon of Material: take DsIcons');
    }
  }
  return found;
}

void main() {
  test('every icon of lib/ is one of DsIcons', () {
    final sources = libSources().toList();
    expect(sources, isNotEmpty);
    expect([
      for (final (p, s) in sources) ...scan(p, s).map((v) => '$v'),
    ], isEmpty);
  });

  test('the scanner finds the icons that are not ours', () {
    const source = '''
class A {
  // Icons.add in a comment is not an icon.
  final a = Icons.add;
  final b = CupertinoIcons.back;
  final c = DsIcons.add;
  final d = const IconData(0xe145, fontFamily: 'MaterialIcons');
  final e = const CloseButton();
}
''';
    expect(scan('lib/features/x.dart', source).map((v) => '$v'), [
      'lib/features/x.dart:3: Icons.add: take an icon of DsIcons',
      'lib/features/x.dart:4: CupertinoIcons.back: take an icon of DsIcons',
      'lib/features/x.dart:6: an icon by its code: add it to DsIcons',
      'lib/features/x.dart:7: CloseButton draws an icon of Material: take '
          'DsIcons',
    ]);
  });
}
