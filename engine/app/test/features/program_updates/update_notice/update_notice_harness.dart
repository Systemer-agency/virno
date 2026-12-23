// Drives the new-version notice shown at startup (`UpdateNotice`): the strip,
// «Що нового і завантажити», «Пізніше».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/program_updates/update_notice/update_notice.dart';

import '../../../harness_core/harness.dart';

class UpdateNoticeHarness extends Harness {
  UpdateNoticeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UpdateNoticeHarness>(
    'повідомлення про нову версію',
    _isNotice,
    UpdateNoticeHarness.new,
  );

  static bool _isNotice(Widget w) => w is UpdateNotice;

  /// The strip; absent without a newer version (or after «Пізніше»).
  NoticeBannerHarness get notice =>
      byKey(NoticeBannerHarness.kind, const Key('update-notice'));

  ButtonHarness get openButton => button(const Key('update-notice-open'));

  ButtonHarness get laterButton => button(const Key('update-notice-later'));

  /// «Що нового і завантажити».
  Future<void> open() => openButton.tap();

  /// «Пізніше».
  Future<void> later() => laterButton.tap();
}

/// The notice on any harness.
extension UpdateNoticeLookup on Harness {
  UpdateNoticeHarness get updateNotice =>
      screen.first(UpdateNoticeHarness.kind);
}
