// Harness of a party's documents in its card (`PartyDocumentsPanel`):
// «Документи» of a counterparty and of an employee.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/catalogs/catalog_item_page/party_documents_panel.dart';

import '../../../harness_core/harness.dart';

class PartyDocumentsPanelHarness extends Harness {
  PartyDocumentsPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PartyDocumentsPanelHarness>(
    'документи сторони',
    _isPanel,
    PartyDocumentsPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is PartyDocumentsPanel;

  /// The document list.
  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('party-documents'));

  /// «Сервер ще не повідомляє ролей сторін…»: an older server, which gives only
  /// the documents of the deal's party.
  WidgetHarness get noRolesNotice =>
      byKey(WidgetHarness.kind, const Key('party-documents-no-roles'));

  /// «Документи працівника покаже оновлений сервер…».
  WidgetHarness get unsupportedNotice =>
      byKey(WidgetHarness.kind, const Key('party-documents-unsupported'));
}
