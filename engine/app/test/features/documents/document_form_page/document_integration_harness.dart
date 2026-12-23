// Notes of a document form found while testing against a real ledgerd: the
// read-only note of a service document. The ЄРПН strip of a tax invoice is
// an addition of `vat` (test/features/vat/erpn_strip/).
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';

extension DocumentFormNotes on DocumentFormHarness {
  /// «Службовий документ…»: why the form is read-only.
  WidgetHarness get systemNote =>
      byKey(WidgetHarness.kind, const Key('system-document-note'));
}
