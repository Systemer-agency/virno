// Harness of «Проводки» of an item that is analytics (`ObjectEntriesPanel`):
// the period, the buttons of the reports about the item and «Картка
// аналітики» formed for it.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/catalogs/catalog_item_page/object_entries_panel.dart';

import '../../../harness_core/harness.dart';
import '../../reports/embedded_report_harness.dart';

class ObjectEntriesPanelHarness extends Harness {
  ObjectEntriesPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ObjectEntriesPanelHarness>(
    'проводки елемента',
    _isPanel,
    ObjectEntriesPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is ObjectEntriesPanel;

  /// «З».
  FieldHarness get from => field('entries-from');

  /// «По» (absent when the card gives the end of the period).
  FieldHarness get to => field('entries-to');

  /// «Відкрити у звітах», which opens the item's «Картка аналітики» in the
  /// viewer.
  ButtonHarness get openInReports =>
      button(const Key('object-report-$objectEntriesReport'));

  /// «Інші звіти (N)»: the menu of the other reports about the item.
  WidgetHarness get otherReports =>
      byKey(WidgetHarness.kind, const Key('object-reports-menu'));

  /// Opens «Інші звіти» and chooses the report [code].
  Future<void> chooseReport(String code) async {
    await otherReports.tap();
    await tester.tap(find.byKey(Key('object-report-$code')));
    await tester.pumpAndSettle();
  }

  /// Whether the menu «Інші звіти», opened, lists the report [code].
  bool menuLists(String code) =>
      find.byKey(Key('object-report-$code')).evaluate().isNotEmpty;

  /// The panel's «⋮» on a phone: «Відкрити у звітах», the other reports,
  /// «Зберегти CSV».
  WidgetHarness get phoneMenu =>
      byKey(WidgetHarness.kind, const Key('object-entries-menu'));

  /// Opens [phoneMenu].
  Future<MenuHarness> openPhoneMenu() async {
    await phoneMenu.tap();
    return MenuHarness(tester);
  }

  /// «Картка аналітики» of the item.
  EmbeddedReportHarness get report => first(EmbeddedReportHarness.kind);

  /// Its table.
  ReportTableHarness get table => report.first(ReportTableHarness.kind);
}
