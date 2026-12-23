// Architecture guard for the rule «a screen that shows data is a page». A
// full-window dialog (`DialogSize.full`) hides the side menu and has no «←», so
// it is only for looking at a print or a file: a print preview, an attachment,
// a screenshot being marked up. A card, a list, a history or a calculation with
// rows is a page of the shell (`PageFrame`, a route, `pushPage`).
//
// Like the other guards, the scanner reads the source with comments and string
// contents blanked out (source_scanner.dart).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The files that may open a dialog of `DialogSize.full`, and why.
const fullWindowAllowList = {
  // The size itself and the dialog of the design system that draws it.
  'lib/core/ui/dialog_size.dart': 'the size is declared here',
  'lib/core/ui/ds/dialogs/app_dialog/app_dialog.dart':
      'the dialog of the design system lays the size out',
  // The print preview with its own toolbar (Ctrl+P on a report).
  'lib/features/reports/report_viewer_page/report_print.dart':
      'the preview of a print',
  // A file attached to a document or a card: a PDF, a picture.
  'lib/features/attachments/attachment_viewer/attachment_viewer.dart':
      'the view of a file',
  // The «Повідомити про проблему» screenshot, marked up over the whole window:
  // a picture, not data from the database.
  'lib/core/ui/ds/markup/markup_editor/markup_editor.dart':
      'a screenshot being marked',
};

/// Matches `DialogSize.full`, also through an import prefix
/// (`ui.DialogSize.full`), and the dot shorthand `.full` (`size: .full`, Dart
/// 3.10). The shorthand does not name the type, so the scanner cannot tell
/// `DialogSize` from `CardSize`: a shorthand `.full` is reported anywhere
/// outside the list; write the type.
final _full = RegExp(
  r'(?<!\w)DialogSize\s*\.\s*full\b|(?<![\w)\]?!.\s])\s*\.\s*full\b',
);

/// The uses of `DialogSize.full` in [source] of [path]: «path:line».
List<String> scan(String path, String source) {
  final src = blankCommentsAndStrings(source);
  return [
    for (final m in _full.allMatches(src)) '$path:${lineOf(src, m.start)}',
  ];
}

void main() {
  test('DialogSize.full only for a print or a file; a screen with data is '
      'a page', () {
    final sources = libSources().toList();
    expect(sources, isNotEmpty);
    final found = [
      for (final (path, source) in sources)
        if (!fullWindowAllowList.containsKey(path)) ...scan(path, source),
    ];
    expect(
      found,
      isEmpty,
      reason:
          'A dialog over the whole window hides the side menu and has no '
          '«←»: a screen that shows data is a page of the shell (PageFrame, '
          'a route, pushPage)',
    );
  });

  test('every file of the list still exists and uses the size', () {
    final sources = {for (final (p, s) in libSources()) p: s};
    for (final path in fullWindowAllowList.keys) {
      expect(sources.containsKey(path), isTrue, reason: '$path is gone');
      expect(
        scan(path, sources[path]!),
        isNotEmpty,
        reason: '$path no longer uses DialogSize.full: drop it from the list',
      );
    }
  });

  test('the scanner finds the size and lets comments and strings through', () {
    const source = '''
// AppDialog(size: DialogSize.full) in a comment
final a = 'DialogSize.full';
final b = AppDialog(size: DialogSize.full, child: c);
final d = AppDialog(size: DialogSize.large, child: c);
final e = MyDialogSize.full;
final f = AppDialog(size: ui.DialogSize.full, child: c);
final g = AppDialog(size: .full, child: c);
final h = AppCard(size: CardSize.full, child: c);
final i = choice.full;
final j = choices[0].full || pick()!.full;
''';
    expect(scan('lib/x.dart', source), [
      'lib/x.dart:3',
      'lib/x.dart:6',
      'lib/x.dart:7',
    ]);
  });
}
