// Harness for the window of a desktop build whose local server did not start
// (`LocalBackendError`): the reason, the output of `ledgerd` and «Спробувати
// знову».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/local_backend_error/local_backend_error.dart';

import '../../harness_core/harness.dart';

class LocalBackendErrorHarness extends Harness {
  LocalBackendErrorHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<LocalBackendErrorHarness>(
    'сервер не запустився',
    _isError,
    LocalBackendErrorHarness.new,
  );

  static bool _isError(Widget w) => w is LocalBackendError;

  /// «Спробувати знову» (`local-backend-retry`).
  ButtonHarness get retryButton => button(const Key('local-backend-retry'));

  /// Presses «Спробувати знову».
  Future<void> retry() => retryButton.tap();
}

/// The error window on the screen.
extension LocalBackendErrorLookup on Harness {
  LocalBackendErrorHarness get localBackendError =>
      screen.first(LocalBackendErrorHarness.kind);
}
