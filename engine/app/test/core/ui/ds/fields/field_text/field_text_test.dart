// Tests `DsFieldText`, the value line of a decorator field: a single line with
// an ellipsis, in the text style of a `TextField`.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('one line with an ellipsis in the style of a field text', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 300,
        child: Column(
          children: [
            InputDecorator(
              decoration: InputDecoration(labelText: 'Номер'),
              child: DsFieldText('00012', textAlign: TextAlign.right),
            ),
            TextField(decoration: InputDecoration(labelText: 'Назва')),
          ],
        ),
      ),
    );
    final value = screen.first(DsFieldTextHarness.kind);
    expect(value.text, '00012');
    expect(value.maxLines, 1);
    expect(value.overflow, TextOverflow.ellipsis);
    expect(value.textAlign, TextAlign.right);
    final field = screen.textField('Назва');
    expect(value.style?.fontSize, field.fontSizes.first);
  });
}
