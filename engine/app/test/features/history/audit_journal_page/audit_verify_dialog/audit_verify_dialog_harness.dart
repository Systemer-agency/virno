// Harness of «Перевірити цілісність» (`AuditVerifyDialog`): the progress,
// «Журнал цілісний» or the banner of a broken chain.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/history/audit_journal_page/audit_verify_dialog/audit_verify_dialog.dart';

import '../../../../harness_core/harness.dart';

/// `AuditVerifyDialog`: «Цілісність журналу змін».
class AuditVerifyDialogHarness extends AppDialogHarness {
  AuditVerifyDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AuditVerifyDialogHarness>(
    'перевірка цілісності',
    _isVerify,
    AuditVerifyDialogHarness.new,
  );

  static bool _isVerify(Widget w) => w is AuditVerifyDialog;

  /// «Журнал цілісний: …».
  WidgetHarness get ok =>
      byKey(WidgetHarness.kind, const Key('audit-verify-ok'));

  /// The banner of a broken chain.
  NoticeBannerHarness get broken =>
      byKey(NoticeBannerHarness.kind, const Key('audit-verify-broken'));
}
