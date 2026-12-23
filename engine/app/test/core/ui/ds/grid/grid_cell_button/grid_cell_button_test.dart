// Tests `DsGridCellButton`, the calendar or picker button of the current cell:
// for the mouse only and outside the focus order (F4 opens the same).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('a click opens; no Tab stop; fits a grid row', (tester) async {
    var opened = 0;
    final screen = await pumpComponent(
      tester,
      DsGridCellButton(
        icon: Icons.calendar_today,
        tooltip: 'Календар (F4)',
        onPressed: () => opened++,
      ),
    );
    final button = screen.first(DsGridCellButtonHarness.kind);
    expect(button.icon, Icons.calendar_today);
    expect(button.tooltip, 'Календар (F4)');
    expect(button.excludedFromFocus, isTrue);
    expect(button.size.height, lessThanOrEqualTo(DsGrid.rowHeight));
    await button.tap();
    expect(opened, 1);
  });
}
