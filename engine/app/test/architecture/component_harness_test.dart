import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';
import 'component_harness_map.dart';
import 'source_scanner.dart';

/// Every component has a harness and a mirrored test folder
/// (the A4 layout):
///
/// * a component folder `lib/<path>/D/` (it holds `D.dart`) under
///   `lib/core/ui`, `lib/shell`, `lib/features` has `test/<path>/D/` with
///   `D_harness.dart` and `D_test.dart`;
/// * every public widget of `lib/core/ui/**`, `lib/shell/**` and every
///   `*Page` / `*Dialog` of `lib/features/**` has `<Widget>Harness` (or the
///   harness named in [componentHarnessMap]) and that harness is used in at
///   least one `*_test.dart`.
///
/// No allow-list: a component without a test gets one.
void main() {
  final lib = [for (final root in componentRoots) ...dartSources(root)];
  final tests = dartSources('test').toList();
  final harnesses = {
    for (final (path, src) in tests) ...{
      for (final h in harnessClassesIn(src)) h: path,
    },
  };
  final testCode = [
    for (final (path, src) in tests)
      if (path.endsWith('_test.dart')) blankCommentsAndStrings(src),
  ].join('\n');

  test('every component folder has a mirrored harness and test', () {
    final testFiles = {for (final (p, _) in tests) p};
    final missing = [
      for (final dir in componentFolders(lib.map((e) => e.$1)))
        for (final need in mirrorFiles(dir))
          if (!testFiles.contains(need)) '$dir: missing $need',
    ];
    expect(missing, isEmpty);
  });

  test('every component has a harness used by a test', () {
    final problems = <String>[];
    for (final (path, src) in lib) {
      for (final widget in widgetClassesIn(src)) {
        if (!needsHarness(path, widget)) continue;
        final h = componentHarnessMap[widget] ?? '${widget}Harness';
        if (!harnesses.containsKey(h)) {
          problems.add('$path: $widget has no $h');
        } else if (!RegExp('\\b$h\\b').hasMatch(testCode)) {
          problems.add('$path: $h is not used in any *_test.dart');
        }
      }
    }
    expect(problems, isEmpty);
  });

  test('the mapping table names real widgets and harnesses', () {
    final widgets = {for (final (_, src) in lib) ...widgetClassesIn(src)};
    final stale = [
      for (final MapEntry(key: w, value: h) in componentHarnessMap.entries)
        if (!widgets.contains(w) || !harnesses.containsKey(h)) '$w → $h',
      for (final MapEntry(key: w, value: h) in componentHarnessMap.entries)
        if (h == '${w}Harness') '$w → $h (regular name, drop the entry)',
    ];
    expect(stale, isEmpty);
  });

  group('the scanner', () {
    test('finds component folders and their mirror files', () {
      final dirs = componentFolders([
        'lib/core/ui/ds/buttons/danger_button/danger_button.dart',
        'lib/core/ui/ds/buttons/button_style.dart',
        'lib/features/vat/vat_page/vat_page.dart',
        'lib/features/vat/vat_page/vat_tabs.dart',
        'lib/features/vat/vat_api.dart',
        'lib/core/models/models/models.dart',
      ]).toList();
      expect(dirs, [
        'lib/core/ui/ds/buttons/danger_button',
        'lib/features/vat/vat_page',
      ]);
      expect(mirrorFiles('lib/features/vat/vat_page'), [
        'test/features/vat/vat_page/vat_page_harness.dart',
        'test/features/vat/vat_page/vat_page_test.dart',
      ]);
    });

    test('finds public widgets, skips private ones and comments', () {
      const src = '''
// class Hidden extends StatelessWidget {}
class DangerButton extends StatelessWidget {}
class _Inner extends StatefulWidget {}
class Grid<T> extends StatefulWidget {}
class Scope extends InheritedNotifier<ValueNotifier<int>> {}
class Model {}
''';
      expect(widgetClassesIn(src), ['DangerButton', 'Grid', 'Scope']);
    });

    test('a feature needs harnesses only for pages and dialogs', () {
      expect(needsHarness('lib/features/vat/vat_page.dart', 'VatPage'), true);
      expect(needsHarness('lib/features/vat/x.dart', 'XmlViewerDialog'), true);
      expect(needsHarness('lib/features/vat/x.dart', 'VatTotals'), false);
      expect(needsHarness('lib/core/ui/x.dart', 'Anything'), true);
    });

    test('finds harness classes', () {
      const src = '''
class DangerButtonHarness extends ButtonHarness {}
final class TableHarness extends Harness {}
// class GhostHarness {}
extension TableParts on TableHarness {}
''';
      expect(harnessClassesIn(src), ['DangerButtonHarness', 'TableHarness']);
    });
  });
}
