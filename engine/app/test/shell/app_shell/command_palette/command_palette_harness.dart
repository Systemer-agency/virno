// Harness of the command palette (Ctrl+K, `CommandPaletteDialog`): the
// query and the commands found.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/command_palette/command_palette.dart';

import '../../../harness_core/harness.dart';

class CommandPaletteDialogHarness extends Harness {
  CommandPaletteDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CommandPaletteDialogHarness>(
    'палітра команд',
    _isPalette,
    CommandPaletteDialogHarness.new,
  );

  static bool _isPalette(Widget w) => w is CommandPaletteDialog;

  DsSearchFieldHarness get query =>
      byKey(DsSearchFieldHarness.kind, const Key('palette-query'));

  static const _entry = HarnessKind<WidgetHarness>(
    'команда',
    _isEntry,
    WidgetHarness.new,
  );

  static bool _isEntry(Widget w) => w is InkWell;

  /// The titles of the groups: «У розділі «…»», «У всій програмі».
  List<String> get titles => [
    for (final t in all(SectionTitleHarness.kind)) t.text,
  ];

  /// The labels of the found commands (label and category).
  List<String> get entries => [for (final e in all(_entry)) e.text];

  /// The found parts highlighted in the label of each command found, in
  /// the order of the list.
  List<List<String>> get marked => [
    for (final m in all(MatchTextHarness.kind)) m.marked,
  ];

  /// Types [text] into the query.
  Future<void> search(String text) => query.enterText(text);

  /// What the field says while it is empty.
  String? get hint => query.widgetAs<DsSearchField>().hint;

  /// Enter: runs the command under the cursor.
  Future<void> runSelected() => keys.enter();

  /// Esc: closes the palette.
  Future<void> close() => keys.escape();

  /// Clicks the first command whose text contains [label].
  Future<void> run(String label) =>
      where(_entry, (e) => e.texts.contains(label), what: '«$label»').tap();
}
