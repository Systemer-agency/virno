// Harness of «Журнал серверних дій» (`ServerJournalDialog`), opened from the
// database list of the login screen.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// `ServerJournalDialog` (key `server-journal-dialog`): the table of server
/// actions, «Оновити», «Старіші».
class ServerJournalDialogHarness extends AppDialogHarness {
  ServerJournalDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ServerJournalDialogHarness>(
    'журнал серверних дій',
    _isDialog,
    ServerJournalDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The dialog on the screen (by its key).
  static ServerJournalDialogHarness on(Harness screen) => screen.byKey(
    ServerJournalDialogHarness.kind,
    const Key('server-journal-dialog'),
  );

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// The whole text of the selected row under the table (the column
  /// «Дія» cuts a long action).
  NoticeBannerHarness get details =>
      byKey(NoticeBannerHarness.kind, const Key('server-journal-details'));

  /// The result of the row at display position [position] («Виконано»,
  /// «Лишено бухгалтерові», «Відмовлено») and its tone.
  StatusPillHarness outcome(int position) =>
      table.row(position).first(StatusPillHarness.kind);
  ButtonHarness get olderButton =>
      button(const Key('action-serverJournalOlder'));
  ButtonHarness get refreshButton =>
      button(const Key('action-serverJournalRefresh'));
}
