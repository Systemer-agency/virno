// Drives the postings panel at the bottom of a document form: its states (not
// posted, new, stale), the total of the GL entries, the drill-down menu of an
// entry and the split with the form; its tab strip (`panel-gl`,
// `panel-reg-<register>`, `panel-related`, `panel-versions`) and content, with
// «Пов'язані документи» as a tree-table.
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/documents/document_form_page/document_panels/document_panels.dart';

import '../../../../core/ui/tree_table/tree_table_harness.dart';
import '../../../../harness_core/harness.dart';

/// The postings panel of a document form: its tab strip (`panel-gl`,
/// `panel-reg-<register>`, `panel-related`, `panel-versions`) and content.
class DocumentPanelsHarness extends Harness {
  DocumentPanelsHarness(super.tester, super.root, super.description);

  /// The header strip of the panel.
  AppTabBarHarness get tabs =>
      byKey(AppTabBarHarness.kind, const Key('postings-header'));

  /// The tab with [key] (`panel-gl`, `panel-reg-goods`, `panel-versions`).
  WidgetHarness tab(String key) => byKey(WidgetHarness.kind, Key(key));

  Future<void> showGl() => _show('panel-gl');
  Future<void> showRelated() => _show('panel-related');
  Future<void> showVersions() => _show('panel-versions');

  /// Shows the tab of the register [register].
  Future<void> showRegister(String register) => _show('panel-reg-$register');

  /// Clicks the tab with [key]; a strip wider than its place is scrolled to it
  /// ([AppTabBarHarness.select]).
  Future<void> _show(String key) async {
    await tab(key).ensureVisible();
    await tab(key).tap();
  }

  /// The panel content (`DocumentPanels`).
  WidgetHarness get content => first(WidgetHarness.ofType<DocumentPanels>());

  /// The GL entries (`panel-gl-table`).
  DenseTableHarness get glTable =>
      byKey(DenseTableHarness.kind, const Key('panel-gl-table'));

  /// «?» of the current GL entry: its amount has an explanation
  /// (`action:explain-entry`).
  ExplainButtonHarness get glExplainButton =>
      byKey(ExplainButtonHarness.kind, const Key('gl-explain'));

  /// The table of the register shown.
  DenseTableHarness get table => content.first(DenseTableHarness.kind);

  /// «Проводок: 2 · Сума: …» in the header.
  String get summary =>
      byKey(WidgetHarness.kind, const Key('postings-summary')).value;

  /// «Пов'язані документи», the subordination tree (`related-tree`).
  TreeTableHarness get relatedTree =>
      byKey(TreeTableHarness.kind, const Key('related-tree'));

  /// The documents of «Пов'язані документи», top to bottom («Надходження
  /// на банківський рахунок НБ-000004 від 20.03.2026»).
  List<String> get relatedLines => relatedTree.rows;

  /// Opens the related document [line] (a double click, as Enter).
  Future<void> openRelated(String line) => relatedTree.open(line);

  /// Ins on the row under the cursor of «Пов'язані документи»: the menu of
  /// «Створити на підставі…» of its document.
  Future<MenuHarness> insertOnRelated() async {
    await relatedTree.press(LogicalKeyboardKey.insert);
    return MenuHarness(tester);
  }

  /// «Створити на підставі…» of the empty «Пов'язані документи».
  EntryMenuButtonHarness get relatedBasedOn =>
      byKey(EntryMenuButtonHarness.kind, const Key('related-based-on'));

  /// «Згорнути / Розгорнути панель».
  Future<void> toggle() => toggleButton.tap();

  ToolbarIconButtonHarness get toggleButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('postings-toggle'));

  // ---- states, total, drill-down -------------------------------------

  /// The note in place of the entries: `not-posted`, `new`, `stale`,
  /// `not-saved` … (key `panel-<state>`).
  WidgetHarness note(String state) =>
      byKey(WidgetHarness.kind, Key('panel-$state'));

  /// «Провести» in the note of a draft.
  ButtonHarness get postButton => button(const Key('panel-post'));

  /// «Разом: …» under the GL entries.
  String get glTotal =>
      byKey(GridFooterHarness.kind, const Key('panel-gl-total')).text;

  /// The height of the panel (`DocumentPanels`).
  double get height => content.size.height;

  /// The menu of an entry (Enter on it): card, analysis, trial balance.
  DrillMenuDialogHarness get drillMenu => screen.drillMenu;
}
