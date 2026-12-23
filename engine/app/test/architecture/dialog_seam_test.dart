import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Every dialog opens through the seam
/// `lib/core/ui/app_dialog/app_dialog.dart`: only there is the presentation of
/// dialogs decided (an overlay today, a native window later). A direct call of
/// a Material / Cupertino / widgets dialog function elsewhere in `lib/` would
/// bypass it.
const _seam = 'lib/core/ui/app_dialog/app_dialog.dart';

/// Functions that push a dialog route. `showMenu` / `PopupMenuButton` are
/// popups, not dialogs (they stay inside the window that shows them).
const _dialogFunctions = [
  'showDialog',
  'showGeneralDialog',
  'showAdaptiveDialog',
  'showRawDialog',
  'showDatePicker',
  'showDateRangePicker',
  'showTimePicker',
  'showCupertinoDialog',
  'showCupertinoModalPopup',
  'showModalBottomSheet',
  'showBottomSheet',
  'showSearch',
];

/// Dialog routes pushed by hand.
const _dialogRoutes = ['DialogRoute', 'RawDialogRoute', 'CupertinoDialogRoute'];

final _call = RegExp(
  '\\b(${_dialogFunctions.join('|')})\\s*(<[^;{}]*?>)?\\s*\\(',
);
final _route = RegExp(
  '\\b(${_dialogRoutes.join('|')})\\s*(<[^;{}]*?>)?\\s*\\(',
);

/// [source] without comments and string literals (their text may name the
/// functions), keeping the line breaks for the line numbers.
String _code(String source) {
  final out = StringBuffer();
  var i = 0;
  while (i < source.length) {
    final c = source[i];
    final next = i + 1 < source.length ? source[i + 1] : '';
    if (c == '/' && next == '/') {
      while (i < source.length && source[i] != '\n') {
        i++;
      }
      continue;
    }
    if (c == '/' && next == '*') {
      i += 2;
      while (i < source.length &&
          !(source[i] == '*' &&
              i + 1 < source.length &&
              source[i + 1] == '/')) {
        if (source[i] == '\n') out.write('\n');
        i++;
      }
      i += 2;
      continue;
    }
    if (c == "'" || c == '"') {
      final triple = source.startsWith(c * 3, i);
      final quote = triple ? c * 3 : c;
      i += quote.length;
      while (i < source.length && !source.startsWith(quote, i)) {
        if (source[i] == r'\') i++;
        if (i < source.length && source[i] == '\n') out.write('\n');
        i++;
      }
      i += quote.length;
      out.write('""');
      continue;
    }
    out.write(c);
    i++;
  }
  return out.toString();
}

List<String> _violations(String path, String source) {
  final code = _code(source);
  return [
    for (final m in [..._call.allMatches(code), ..._route.allMatches(code)])
      '$path:${'\n'.allMatches(code.substring(0, m.start)).length + 1}: '
          '${m.group(1)}',
  ];
}

void main() {
  test('dialogs open only through the seam (core/ui/app_dialog.dart)', () {
    final files = Directory('lib')
        .listSync(recursive: true)
        .whereType<File>()
        .where((f) => f.path.endsWith('.dart'))
        .toList();
    expect(files, isNotEmpty);
    final violations = [
      for (final f in files)
        if (f.path.replaceAll(r'\', '/') != _seam)
          ..._violations(f.path, f.readAsStringSync()),
    ];
    expect(
      violations,
      isEmpty,
      reason:
          'Open dialogs with showAppDialog / showAppDatePicker '
          '($_seam)',
    );
    // The seam itself is where the dialogs are opened (through a
    // `DialogRoute`).
    expect(
      _code(File(_seam).readAsStringSync()),
      contains('extends DialogRoute'),
    );
  });

  // A `MenuAnchor` menu is an overlay that no navigator sees; only
  // `BackMenuAnchor` makes it a «назад» layer. Route menus (`showMenu`,
  // `PopupMenuButton`) become layers through the observer of the router
  // (`MenuRouteLayers`), so they need no seam.
  test('every MenuAnchor is a BackMenuAnchor (a layer of «назад»)', () {
    const own = 'lib/core/ui/actions/back_menu_anchor/back_menu_anchor.dart';
    final anchor = RegExp(r'(?<![A-Za-z_])MenuAnchor\s*\(');
    final violations = [
      for (final f in Directory('lib').listSync(recursive: true))
        if (f is File &&
            f.path.endsWith('.dart') &&
            f.path.replaceAll(r'\', '/') != own)
          for (final m in anchor.allMatches(_code(f.readAsStringSync())))
            '${f.path}: MenuAnchor at ${m.start}',
    ];
    expect(violations, isEmpty, reason: 'Use BackMenuAnchor ($own)');
    expect(_code(File(own).readAsStringSync()), contains('MenuAnchor('));
  });

  // A phone window has no room beside a menu, so a finger could not open a
  // submenu there. `ActionMoreButton` opens the menu of an entry in place of
  // the first one; a screen's own phone menu names its entries one by one.
  test('a submenu beside a menu — only in ActionMoreButton', () {
    const own = 'lib/core/ui/actions/action_menu/action_menu.dart';
    final violations = [
      for (final f in Directory('lib').listSync(recursive: true))
        if (f is File &&
            f.path.endsWith('.dart') &&
            f.path.replaceAll(r'\', '/') != own)
          for (final m in 'SubmenuButton('.allMatches(
            _code(f.readAsStringSync()),
          ))
            '${f.path}: SubmenuButton at ${m.start}',
    ];
    expect(violations, isEmpty, reason: 'Use ActionMoreButton ($own)');
    expect(_code(File(own).readAsStringSync()), contains('SubmenuButton('));
  });

  test('the scanner sees calls and ignores comments and strings', () {
    const source = '''
// showDialog(context: c) in a comment
/* showDatePicker( */
final a = 'showDialog(';
Future<void> f() async {
  await showDialog<bool>(context: c, builder: b);
  await showDatePicker(context: c, firstDate: d, lastDate: d);
  Navigator.of(c).push(DialogRoute<void>(context: c, builder: b));
  await showAppDialog<void>(c, builder: b);
}
''';
    expect(_violations('x.dart', source), [
      'x.dart:5: showDialog',
      'x.dart:6: showDatePicker',
      'x.dart:7: DialogRoute',
    ]);
  });
}
