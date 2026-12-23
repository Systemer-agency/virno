// The history parts of a document form: the versions tab of the postings
// panel, the read-only version (`VersionSnapshotDialog`) and the strip
// «Цей документ змінено: …».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/documents/document_form_page/document_panels/document_panels.dart';

import '../../../../harness_core/harness.dart';
import '../../../history/version_history_table_harness.dart';

class VersionSnapshotDialogHarness extends AppDialogHarness {
  VersionSnapshotDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VersionSnapshotDialogHarness>(
    'версія документа',
    _isSnapshot,
    VersionSnapshotDialogHarness.new,
  );

  static bool _isSnapshot(Widget w) => w is VersionSnapshotDialog;

  /// «Що змінилося».
  Future<void> showDiff() =>
      byKey(WidgetHarness.kind, const Key('snapshot-tab-diff')).tap();
}

extension DocumentHistory on DocumentFormHarness {
  /// «⋮» → the panel → «Версії»: the versions of the document.
  Future<VersionHistoryTableHarness> openVersions() async {
    await openPanel('movements');
    await panels.showVersions();
    return versions;
  }

  VersionHistoryTableHarness get versions =>
      first(VersionHistoryTableHarness.kind);

  /// «Цей документ змінено: …» (`doc-stale-note`).
  NoticeBannerHarness get staleNote =>
      byKey(NoticeBannerHarness.kind, const Key('doc-stale-note'));

  /// «Порівняти» of the strip.
  ButtonHarness get staleCompareButton =>
      button(const Key('doc-stale-compare'));
}
