// `DsReadOnlyField`: a value shown in the frame of a field, never editable.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('label and value; not enabled for input', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 300,
        child: DsReadOnlyField(
          label: 'Номер',
          text: '00012',
          textAlign: TextAlign.right,
        ),
      ),
    );
    final number = screen.first(DsReadOnlyFieldHarness.kind);
    expect((number.label, number.text), ('Номер', '00012'));
    expect(number.isEnabled, isFalse);
    expect(number.first(DsFieldTextHarness.kind).textAlign, TextAlign.right);
  });
}
