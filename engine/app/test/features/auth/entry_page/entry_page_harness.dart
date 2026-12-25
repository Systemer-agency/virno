// Harness of the way to the entry page of the server (`EntryPageRedirect`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/auth/entry_page/entry_page.dart';

import '../../../harness_core/harness.dart';

class EntryPageRedirectHarness extends Harness {
  EntryPageRedirectHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<EntryPageRedirectHarness>(
    'перехід на сторінку входу сервера',
    _isRedirect,
    EntryPageRedirectHarness.new,
  );

  static bool _isRedirect(Widget w) => w is EntryPageRedirect;

  /// Goes there by the button: the browser did not go by itself.
  Future<void> go() => button(const Key('entry-page-go')).tapWithoutSettle();
}
