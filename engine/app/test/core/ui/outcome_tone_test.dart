// toneOfOutcome: the colour of a status by its meaning in the model.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/ds/tokens/ds_tone.dart';
import 'package:oblik/core/ui/outcome_tone.dart';

void main() {
  test('each outcome has its tone', () {
    expect(toneOfOutcome(ValueOutcome.done), StatusTone.success);
    expect(toneOfOutcome(ValueOutcome.attention), StatusTone.warning);
    expect(toneOfOutcome(ValueOutcome.failed), StatusTone.error);
    expect(toneOfOutcome(ValueOutcome.pending), StatusTone.pending);
    expect(toneOfOutcome(ValueOutcome.neutral), StatusTone.neutral);
  });

  test('every outcome is covered and the tones differ', () {
    final tones = {for (final o in ValueOutcome.values) toneOfOutcome(o)};
    expect(tones, hasLength(ValueOutcome.values.length));
  });
}
