// `GridHeaderLabel`: the label of a header cell; the sort arrow follows a
// text label and precedes a numeric one, so it never touches the next
// column.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('unsorted: no arrow; sorted: the arrow on the right side', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 600,
        child: Column(
          children: [
            GridHeaderLabel('Назва', key: Key('plain')),
            GridHeaderLabel('Назва', key: Key('text'), ascending: false),
            GridHeaderLabel(
              'Сума',
              key: Key('number'),
              numeric: true,
              ascending: true,
            ),
          ],
        ),
      ),
    );
    final plain = screen.byKey(GridHeaderLabelHarness.kind, const Key('plain'));
    expect(
      (plain.label, plain.ascending, plain.hasArrow),
      ('Назва', null, false),
    );

    final text = screen.byKey(GridHeaderLabelHarness.kind, const Key('text'));
    expect(text.arrow.ascending, isFalse);
    expect(text.arrowBeforeLabel, isFalse);

    final number = screen.byKey(
      GridHeaderLabelHarness.kind,
      const Key('number'),
    );
    expect(number.arrow.ascending, isTrue);
    expect(number.arrowBeforeLabel, isTrue);
    // A numeric label is right aligned.
    expect(number.labelText.rect.right, greaterThan(500));
  });
}
