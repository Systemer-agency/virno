// The header of a document form: the date input and the note of a locked
// period; what has the keyboard focus (Tab order).
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';

extension DocumentHeader on DocumentFormHarness {
  /// The text field of «Дата».
  TextFieldHarness get dateInput => date.first(TextFieldHarness.kind);

  /// «Період закрито …» over the form.
  WidgetHarness get lockedPeriodNote =>
      byKey(WidgetHarness.kind, const Key('locked-period-note'));
}
