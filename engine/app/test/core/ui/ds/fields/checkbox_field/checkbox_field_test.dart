// `DsCheckboxField`: a flag with its label, toggled by a click.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('a click toggles the flag', (tester) async {
    var checked = false;
    final screen = await pumpComponent(
      tester,
      StatefulBuilder(
        builder: (context, setState) => SizedBox(
          width: 300,
          child: DsCheckboxField(
            label: 'Закрито',
            value: checked,
            onChanged: (v) => setState(() => checked = v),
          ),
        ),
      ),
    );
    final flag = screen.first(DsCheckboxHarness.kind);
    expect(
      (flag.label, flag.isChecked, flag.isEnabled),
      ('Закрито', false, true),
    );
    await flag.toggle();
    expect(flag.isChecked, isTrue);
    expect(checked, isTrue);
    await flag.toggle();
    expect(flag.isChecked, isFalse);
  });

  testWidgets('without onChanged the flag is disabled', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 300,
        child: DsCheckboxField(label: 'Закрито', value: true, onChanged: null),
      ),
    );
    final flag = screen.first(DsCheckboxHarness.kind);
    expect((flag.isChecked, flag.isEnabled), (true, false));
  });

  testWidgets('among buttons: as wide as its label, a click on the box or '
      'the words and Space toggle, one check box for a screen reader', (
    tester,
  ) async {
    var checked = false;
    final screen = await pumpComponent(
      tester,
      Align(
        alignment: Alignment.topLeft,
        child: StatefulBuilder(
          builder: (context, setState) => DsCheckboxField.inline(
            label: 'Провести створені документи',
            value: checked,
            onChanged: (v) => setState(() => checked = v),
          ),
        ),
      ),
    );
    final flag = screen.first(DsCheckboxHarness.kind);
    // As wide as its words in the test font (a square per character), not as
    // the window.
    expect(flag.size.width, lessThan(450));
    expect(flag.size.height, greaterThanOrEqualTo(DsSize.control));
    await flag.toggle();
    expect(checked, isTrue);
    await flag.clickLabel();
    expect(checked, isFalse);
    await screen.keys.tab();
    await screen.keys.space();
    expect(checked, isTrue);
    expect(
      flag.semanticsNode,
      isSemantics(
        label: 'Провести створені документи',
        hasCheckedState: true,
        isChecked: true,
        hasEnabledState: true,
        isEnabled: true,
        isFocusable: true,
        isFocused: true,
        hasTapAction: true,
        hasFocusAction: true,
      ),
    );
  });

  testWidgets('a read-only flag shows why under the box', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 300,
        child: DsCheckboxField(
          label: 'Платник ПДВ',
          value: true,
          onChanged: null,
          helperText: 'Змінюється документом «Податковий статус»',
        ),
      ),
    );
    final flag = screen.first(DsCheckboxHarness.kind);
    expect(
      (flag.isEnabled, flag.helperText),
      (false, 'Змінюється документом «Податковий статус»'),
    );
  });
}
