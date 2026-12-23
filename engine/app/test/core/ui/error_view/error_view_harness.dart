import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/error_view/error_view.dart';

import '../../../harness_core/harness.dart';

/// `ErrorPanel`: the error of a page or a block, with «Повторити».
class ErrorPanelHarness extends Harness {
  ErrorPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ErrorPanelHarness>(
    'помилка',
    _isError,
    ErrorPanelHarness.new,
  );

  static bool _isError(Widget w) => w is ErrorPanel;

  ErrorPanel get _panel => widgetAs<ErrorPanel>();

  /// The error as shown.
  String get message => describeError(_panel.error);

  /// The lines under it.
  List<String> get details => errorDetailsOf(_panel.error);

  /// Where the message is.
  Rect get messageRect => tester.getRect(inside(find.text(message)).first);

  bool get canRetry => _panel.onRetry != null;

  /// Shown as «Немає доступу» (1007 `FORBIDDEN`), not as an error.
  bool get isNoAccess => keyed(ErrorPanel.noAccessKey).evaluate().isNotEmpty;

  /// «Повторити».
  ButtonHarness get retryButton => first(ButtonHarness.kind);

  Future<void> retry() => retryButton.tap();
}

/// `ErrorBanner`: the error of a failed action above a form, a
/// `NoticeBanner` of the error tone with the field messages under it.
class ErrorBannerHarness extends Harness {
  ErrorBannerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ErrorBannerHarness>(
    'банер помилки',
    _isErrorBanner,
    ErrorBannerHarness.new,
  );

  static bool _isErrorBanner(Widget w) => w is ErrorBanner;

  /// The notice the banner draws.
  NoticeBannerHarness get notice => first(NoticeBannerHarness.kind);

  /// The error as shown.
  String get message => notice.message;

  /// The field messages under it.
  List<String> get details => notice.details;

  /// Whether it spans the form flush with its edges.
  bool get isStrip => widgetAs<ErrorBanner>().strip;

  /// «Закрити».
  Future<void> close() => notice.close();
}
