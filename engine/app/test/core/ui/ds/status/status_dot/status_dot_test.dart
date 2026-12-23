// Tests `StatusDot`, the connection indicator: a tone and a tooltip saying what
// it means.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the tone and the tooltip it is given', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          StatusDot(
            key: Key('on'),
            tone: StatusTone.success,
            tooltip: 'Зʼєднано',
          ),
          StatusDot(
            key: Key('off'),
            tone: StatusTone.error,
            tooltip: 'Немає звʼязку',
          ),
        ],
      ),
    );
    final on = screen.byKey(StatusDotHarness.kind, const Key('on'));
    final off = screen.byKey(StatusDotHarness.kind, const Key('off'));
    expect((on.tone, on.tooltip), (StatusTone.success, 'Зʼєднано'));
    expect((off.tone, off.tooltip), (StatusTone.error, 'Немає звʼязку'));
    expect(screen.hasTooltip('Немає звʼязку'), isTrue);
  });
}
