// `SectionTabs`: a tab strip with its content; a click on a tab shows its
// page.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the first tab is shown; a click switches the page', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 600,
        height: 300,
        child: SectionTabs(
          tabs: const [AppTab('Рахунки'), AppTab('Субконто')],
          children: const [Text('Вміст рахунків'), Text('Вміст субконто')],
        ),
      ),
    );
    final tabs = screen.first(SectionTabsHarness.kind);
    expect(tabs.labels, ['Рахунки', 'Субконто']);
    expect(tabs.selectedLabel, 'Рахунки');
    expect(screen.hasText('Вміст рахунків'), isTrue);
    await tabs.select('Субконто');
    expect(tabs.selectedLabel, 'Субконто');
    expect(screen.hasText('Вміст субконто'), isTrue);
  });
}
