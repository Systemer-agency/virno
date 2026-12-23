// `GenerateButton`: «Сформувати (Ctrl+Enter)» of a report; busy while the
// report is built.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the standard label; a click runs it', (tester) async {
    var runs = 0;
    final screen = await pumpComponent(
      tester,
      GenerateButton(onPressed: () => runs++),
    );
    final run = screen.first(GenerateButtonHarness.kind);
    expect(run.label, 'Сформувати (Ctrl+Enter)');
    expect(run.isEnabled, isTrue);
    expect(run.has(DsSpinnerHarness.kind), isFalse);
    await run.tap();
    expect(runs, 1);
  });

  testWidgets('busy: disabled, a spinner in place of the icon', (tester) async {
    final screen = await pumpComponent(
      tester,
      GenerateButton(busy: true, onPressed: () {}),
      settle: false,
    );
    final run = screen.first(GenerateButtonHarness.kind);
    expect(run.isEnabled, isFalse);
    expect(run.first(DsSpinnerHarness.kind).dimension, DsSize.iconMd);
  });

  testWidgets('a finger reads «Сформувати» without the key', (tester) async {
    var runs = 0;
    final screen = await pumpComponent(
      tester,
      InputModeScope(child: GenerateButton(onPressed: () => runs++)),
    );
    final run = screen.first(GenerateButtonHarness.kind);
    await run.touch();
    expect(runs, 1);
    expect(run.label, 'Сформувати');
  });
}
