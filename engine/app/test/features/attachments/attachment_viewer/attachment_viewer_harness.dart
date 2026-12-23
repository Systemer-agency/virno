// Harness of the viewer of an attached image or PDF (`AttachmentViewer`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/attachments/attachment_viewer/attachment_viewer.dart';

import '../../../harness_core/harness.dart';

class AttachmentViewerHarness extends Harness {
  AttachmentViewerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AttachmentViewerHarness>(
    'перегляд файлу',
    _isViewer,
    AttachmentViewerHarness.new,
  );

  static bool _isViewer(Widget w) => w is AttachmentViewer;

  /// The image is shown in the program.
  bool get showsImage =>
      keyed(const Key('attachment-viewer-image')).evaluate().isNotEmpty;

  /// The note that offers the system viewer (a PDF on the desktop).
  bool get offersSystemViewer =>
      keyed(const Key('attachment-viewer-external')).evaluate().isNotEmpty;

  /// «Зберегти (Ctrl+S)».
  ButtonHarness get saveButton =>
      byKey(ButtonHarness.kind, const Key('attachment-viewer-save'));
}
