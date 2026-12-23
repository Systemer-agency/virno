// Drives the table area of a document form: focuses the tab strip of the tables
// and the row buttons without a click, the way the keyboard reaches them.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';

extension DocumentTableArea on DocumentFormHarness {
  /// Puts the focus on the tab strip of the tables. The strip is one focus
  /// stop: its `Focus` has the tabs excluded below (an `ExcludeFocus`).
  Future<void> focusTableTabs() async {
    final strip = find.descendant(
      of: tableTabs.root,
      matching: find.byWidgetPredicate(
        (w) => w is Focus && w.onFocusChange != null,
      ),
    );
    final aligned = find.descendant(of: strip, matching: find.byType(Align));
    if (aligned.evaluate().isEmpty) {
      throw HarnessFailure('$description: немає фокуса смуги вкладок.');
    }
    // Below the strip's node is the node of the ExcludeFocus of its tabs.
    Focus.of(aligned.evaluate().first).parent!.requestFocus();
    await settle();
  }
}
