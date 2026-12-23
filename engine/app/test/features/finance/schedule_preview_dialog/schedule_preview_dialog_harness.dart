// Harness of `SchedulePreviewDialog`: the rows of the payments, the
// totals and «Створити графік (Ctrl+Enter)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/finance/schedule_preview_dialog/schedule_preview_dialog.dart';

import '../../../harness_core/harness.dart';

class SchedulePreviewDialogHarness extends AppDialogHarness {
  SchedulePreviewDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SchedulePreviewDialogHarness>(
    'графік платежів (попередній)',
    _isPreview,
    SchedulePreviewDialogHarness.new,
  );

  static bool _isPreview(Widget w) => w is SchedulePreviewDialog;

  /// «Створити графік (Ctrl+Enter)» (only for a saved contract).
  ButtonHarness get createButton =>
      button(const Key('finance-schedule-create'));

  /// «Платежів: 3 · Тіло: … · Відсотки: … · Разом: …».
  WidgetHarness get totals =>
      byKey(WidgetHarness.kind, const Key('finance-schedule-totals'));
}

extension SchedulePreviewLookup on Harness {
  /// The preview of a schedule (`finance-schedule-preview`).
  SchedulePreviewDialogHarness get schedulePreview => byKey(
    SchedulePreviewDialogHarness.kind,
    const Key('finance-schedule-preview'),
  );
}
