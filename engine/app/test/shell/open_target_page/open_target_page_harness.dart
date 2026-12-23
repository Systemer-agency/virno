// Harness for the page of a screen link (`OpenTargetPage`, `/open?t=…`): the
// explanation of a target that does not open, «На головну», and the error when
// the server did not answer.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/open_target_page/open_target_page.dart';

import '../../harness_core/harness.dart';

class OpenTargetPageHarness extends Harness {
  OpenTargetPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<OpenTargetPageHarness>(
    'посилання на екран',
    _isPage,
    OpenTargetPageHarness.new,
  );

  static bool _isPage(Widget w) => w is OpenTargetPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// Why the target does not open; absent while it opens.
  EmptyStateHarness get refusal =>
      byKey(EmptyStateHarness.kind, const Key('open-target-refusal'));

  /// The text of [refusal].
  String get reason => refusal.message;

  /// «На головну» under the explanation.
  ButtonHarness get homeButton => button(const Key('open-target-home'));

  /// The server did not answer: the error with «Повторити».
  ErrorPanelHarness get error => first(ErrorPanelHarness.kind);

  /// «Відкриття екрана…» while the target is checked.
  LoadingHarness get loading => first(LoadingHarness.kind);
}

/// The page of a link on any harness (`app.openTargetPage`).
extension OpenTargetPageLookup on Harness {
  OpenTargetPageHarness get openTargetPage =>
      screen.first(OpenTargetPageHarness.kind);
}
