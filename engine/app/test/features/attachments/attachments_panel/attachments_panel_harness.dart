// Harness of the tab «Файли» of a document or a catalog item card
// (`AttachmentsPanel`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/attachments/attachments_panel/attachments_panel.dart';

import '../../../harness_core/harness.dart';

class AttachmentsPanelHarness extends Harness {
  AttachmentsPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AttachmentsPanelHarness>(
    'файли об\'єкта',
    _isPanel,
    AttachmentsPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is AttachmentsPanel;

  /// The files of the object.
  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('attachments-table'));

  /// The table is shown (the object is saved).
  bool get hasTable => has(DenseTableHarness.kind);

  /// «Додати файл (Ins)» / «Записати й додати файл (Ins)».
  ButtonHarness get addButton =>
      byKey(ButtonHarness.kind, const Key('action-attachment.add'));

  /// «Відкрити (F2)».
  ButtonHarness get openButton =>
      byKey(ButtonHarness.kind, const Key('action-attachment.open'));

  /// «Позначити на вилучення (Del)» / «Зняти позначку (Del)».
  ButtonHarness get markButton =>
      byKey(ButtonHarness.kind, const Key('action-attachment.markDeletion'));

  /// Whether the note for an object that is not saved yet is shown.
  bool get showsNotSavedNote =>
      keyed(const Key('attachments-not-saved')).evaluate().isNotEmpty;
}
