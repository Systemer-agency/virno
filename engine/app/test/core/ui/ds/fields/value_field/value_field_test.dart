// `DsValueField`: a value chosen elsewhere (a picker, a dialog), shown in
// the frame of a field with its in-field buttons.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('label, value, in-field button and a click on the field', (
    tester,
  ) async {
    var chosen = 0;
    var tapped = 0;
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 300,
        child: DsValueField(
          label: 'Група',
          text: 'Товари',
          onTap: () => tapped++,
          actions: [
            DsFieldButton(
              id: 'test-1',
              icon: Icons.more_horiz,
              tooltip: 'Вибрати',
              onPressed: () => chosen++,
            ),
          ],
        ),
      ),
    );
    final value = screen.first(DsValueFieldHarness.kind);
    expect(
      (value.label, value.text, value.isReadOnly),
      ('Група', 'Товари', false),
    );
    await value.button('Вибрати').tap();
    expect(chosen, 1);
    await value.first(DsFieldTextHarness.kind).tap();
    expect(tapped, 1);
  });

  testWidgets('a read-only value field says so', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 300,
        child: DsValueField(label: 'Група', text: 'Товари', readOnly: true),
      ),
    );
    expect(screen.first(DsValueFieldHarness.kind).isReadOnly, isTrue);
  });
}
