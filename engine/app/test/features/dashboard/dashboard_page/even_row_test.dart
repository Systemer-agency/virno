// The tiles side by side on the desk: shares of the width, one height, and a tile
// may measure its own room, which an `IntrinsicHeight` does not allow.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/dashboard/dashboard_page/even_row.dart';

import '../../../core/ui/ds/gallery_harness.dart';
import '../../../harness_core/harness.dart';

const _low = Key('low');
const _high = Key('high');

/// Two tiles in the shares 3 : 2; the high one is half as high as it is wide.
Future<(Rect, Rect)> _pump(WidgetTester tester, double width) async {
  final screen = await pumpComponent(
    tester,
    SizedBox(
      width: width,
      child: EvenRow(
        flex: const [3, 2],
        gap: 16,
        children: [
          const SizedBox(key: _low, height: 40),
          LayoutBuilder(
            builder: (_, box) => SizedBox(key: _high, height: box.maxWidth / 2),
          ),
        ],
      ),
    ),
  );
  Rect of(Key key) => screen.byKey(WidgetHarness.kind, key).rect;
  return (of(_low), of(_high));
}

void main() {
  testWidgets('each has its share of the width and all are as high as the '
      'highest; a new width lays them out again', (tester) async {
    for (final width in [1016.0, 516.0]) {
      final (low, high) = await _pump(tester, width);
      final room = width - 16;
      expect(low.width, closeTo(room * 3 / 5, 0.01));
      expect(high.left, closeTo(low.right + 16, 0.01));
      expect(high.width, closeTo(room * 2 / 5, 0.01));
      expect(high.height, closeTo(high.width / 2, 0.01));
      expect(low.height, high.height);
      expect(low.top, high.top);
    }
  });
}
