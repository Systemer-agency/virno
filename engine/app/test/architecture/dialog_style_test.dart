// Architecture guard of the dialogs («Діалоги»): every dialog is an `AppDialog`
// of lib/core/ui/ds/dialogs/ (with a standard size, the shared header and the
// shared order of buttons), and every yes/no question goes through
// `showConfirmDialog`. A feature that builds its own Material dialog, sizes a
// dialog in pixels or writes its own confirmation helper fails here with the
// file, the line and the component to use.
//
// Like the other guards, the scanner reads the source with comments and string
// contents blanked out (source_scanner.dart).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The design-system home: the only place that builds Material dialogs.
const _dsDir = 'lib/core/ui/ds/';

/// The sizes themselves.
const _sizeFile = 'lib/core/ui/dialog_size.dart';

/// Material dialog widgets replaced by the design system, with the
/// replacement.
const _forbiddenCalls = {
  'AlertDialog': 'AppDialog (or showConfirmDialog for a yes/no question)',
  'SimpleDialog': 'DrillMenuDialog',
  'SimpleDialogOption': 'DrillMenuOption / DrillMenuEntry',
  'Dialog': 'AppDialog, or AppDialog.frame for content with its own header',
  'Dialog.fullscreen': 'AppDialog.frame(size: DialogSize.full)',
};

/// Dialogs that return `bool` but are not a plain yes/no question: `true` is a
/// second action of a dialog that shows something. Everything else that asks
/// «yes or no» is `showConfirmDialog`.
const confirmAllowList = {
  // Shows the outcome of a submission; `true` means «Надати пояснення».
  'lib/features/vat/erpn_dialogs/erpn_dialogs.dart',
  // Shows the found mutual debts; `true` means «Заповнити документ» (there is
  // no button when there is nothing to offset).
  'lib/features/trade/debt_offset_suggest/debt_offset_suggest.dart',
  // «Закриття місяця» returns the lock option; the run report returns
  // «proceed» (close the month after a preview).
  'lib/features/closing/closing_page/closing_dialogs/closing_dialogs.dart',
  // Shows the backups of a database; `true` means that a backup was restored.
  'lib/features/bases/base_page/base_page.dart',
  // Shows the closed months that a change of a norm touches (the trial write of
  // the server); `true` means «Записати», which is disabled, with the server's
  // reason, for a user without the right to change closed months
  // (showConfirmDialog has no button of this kind).
  'lib/features/settings/settings_page/norms_view/norm_closed_months_dialog/norm_closed_months_dialog.dart',
};

/// Finds `AppDialog(...)` content put into a box with its own size
/// (`child: SizedBox(width: 480, …)`, the old `content: SizedBox(…)` of an
/// `AlertDialog`): the dialog takes a `DialogSize`, and its content stretches
/// over it.
final _sizedBox = RegExp(r'^(const\s+)?(SizedBox|ConstrainedBox|Container)\b');
final _literalSize = RegExp(
  r'\b(width|maxWidth|minWidth|height|maxHeight)\s*:\s*\d+(\.\d+)?\b',
);

/// A dialog size computed by hand.
final _windowShare = RegExp(
  r'MediaQuery\.(sizeOf|of)\(\s*context\s*\)(\.size)?\.(width|height)\s*\*',
);

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  if (path.startsWith(_dsDir) || path == _sizeFile) return const [];
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, lineOf(src, offset), message));

  for (final MapEntry(key: call, value: instead) in _forbiddenCalls.entries) {
    for (final (start, _) in callsOf(src, call)) {
      report(start, '$call outside the design system: use $instead');
    }
  }
  for (final (start, _) in callsOf(src, 'dialogSize')) {
    report(start, 'dialogSize outside the design system: AppDialog(size:)');
  }
  if (!confirmAllowList.contains(path)) {
    for (final (start, _) in callsOf(src, 'showAppDialog<bool>')) {
      report(
        start,
        'a yes/no dialog of its own: use showConfirmDialog '
        '(destructive: true for a dangerous action)',
      );
    }
  }
  void sizedByHand(int offset) => report(
    offset,
    'a dialog sized in pixels: pass AppDialog(size: DialogSize.…)',
  );
  for (final (_, open) in callsOf(src, 'AppDialog')) {
    final body = src.substring(open, closingOf(src, open));
    for (final m in _windowShare.allMatches(body)) {
      sizedByHand(open + m.start);
    }
    final child = namedArgsAt(src, open)['child'];
    if (child == null || !_sizedBox.hasMatch(child.value)) continue;
    // Only the box's own size counts (`width:` / `height:`, or `constraints:` /
    // `BoxConstraints(maxWidth: …)`), not the sizes deeper in its child.
    final own = namedArgsAt(src, src.indexOf('(', child.start));
    for (final MapEntry(key: name, value: v) in own.entries) {
      final literal = switch (name) {
        'width' || 'height' => RegExp(r'^\d').hasMatch(v.value),
        'constraints' => _literalSize.hasMatch(v.value),
        _ => false,
      };
      if (literal) sizedByHand(v.start);
    }
  }
  return found;
}

void main() {
  test('dialogs are built from the design system (ds/dialogs/)', () {
    final sources = libSources().toList();
    expect(sources, isNotEmpty);
    final violations = [for (final (p, s) in sources) ...scan(p, s)];
    expect(
      violations.map((v) => '$v'),
      isEmpty,
      reason: 'dialogs get their look from lib/core/ui/ds/',
    );
  });

  test('the confirmation allow-list names existing files', () {
    final paths = {for (final (p, _) in libSources()) p};
    for (final p in confirmAllowList) {
      expect(paths, contains(p), reason: 'stale allow-list entry');
    }
  });

  test('the scanner finds dialogs, sizes and confirmations', () {
    const source = '''
// AlertDialog( in a comment
final a = 'SimpleDialog(';
Widget f(BuildContext context) => AlertDialog(title: Text(a));
Widget g() => SimpleDialog(children: [SimpleDialogOption(child: t)]);
Widget h() => Dialog(child: t);
Widget i() => Dialog.fullscreen(child: t);
final s = dialogSize(context);
Future<bool?> j() => showAppDialog<bool>(context, builder: b);
Widget k() => AppDialog(title: 't', child: SizedBox(width: 480, child: t));
Widget l() => AppDialog(
  title: 't',
  child: ConstrainedBox(
    constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.5),
  ),
);
''';
    expect(scan('lib/features/x.dart', source).map((v) => '$v'), [
      startsWith('lib/features/x.dart:3: AlertDialog'),
      startsWith('lib/features/x.dart:4: SimpleDialog '),
      startsWith('lib/features/x.dart:4: SimpleDialogOption'),
      startsWith('lib/features/x.dart:5: Dialog '),
      startsWith('lib/features/x.dart:6: Dialog.fullscreen'),
      startsWith('lib/features/x.dart:7: dialogSize'),
      startsWith('lib/features/x.dart:8: a yes/no dialog'),
      startsWith('lib/features/x.dart:9: a dialog sized in pixels'),
      startsWith('lib/features/x.dart:13: a dialog sized in pixels'),
    ]);
  });

  test('the scanner lets the system, tokens and other sizes through', () {
    const source = '''
Widget f() => AppDialog(
  title: 't',
  size: DialogSize.large,
  child: Row(children: [SizedBox(width: DsSpace.md), Icon(i, size: 18)]),
);
Widget g() => AppDialog.frame(child: t);
Widget g2() => AppDialog(
  title: 't',
  child: Column(children: [SizedBox(width: 170, child: t)]),
);
final s = MyDialog(child: t);
Future<bool> h() => showConfirmDialog(context, title: 't', message: 'm',
    confirmLabel: 'OK');
Future<String?> i() => showAppDialog<String>(context, builder: b);
final w = SizedBox(width: 480);
''';
    expect(scan('lib/features/x.dart', source), isEmpty);
    expect(
      scan(
        'lib/core/ui/ds/dialogs/app_dialog/app_dialog.dart',
        'Dialog(child: t)',
      ),
      isEmpty,
    );
    expect(
      scan(confirmAllowList.first, 'showAppDialog<bool>(context)'),
      isEmpty,
    );
  });
}
