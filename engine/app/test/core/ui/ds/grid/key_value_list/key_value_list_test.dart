// Tests `KeyValueList` and `KeyValueLine`, the label–value pairs of a card; an
// empty value shows a dash.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the pairs in order; an empty value is a dash', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 500,
        child: Column(
          children: [
            KeyValueList(items: [KeyValue('Код', '42'), KeyValue('Назва', '')]),
            KeyValueLine(label: 'Ліміт', value: '1 000,00'),
          ],
        ),
      ),
    );
    final pairs = screen.first(KeyValueListHarness.kind);
    expect(pairs.labels, ['Код', 'Назва']);
    expect(pairs.value('Код'), '42');
    expect(pairs.value('Назва'), '—');
    expect(pairs.values, {'Код': '42', 'Назва': ''});
    // The standalone line (the list may lay out its pairs as lines too).
    final line = screen.all(KeyValueLineHarness.kind).last;
    expect((line.label, line.value), ('Ліміт', '1 000,00'));
  });
}
