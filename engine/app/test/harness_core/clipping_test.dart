// The texts a screen does not show whole (`clipping.dart`):
// what `clippedTexts()` and `ellipsizedCells()` find and what they leave.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/grid/grid_header_label/grid_header_label.dart';

import 'harness.dart';

const _long = 'Реалізація товарів і послуг за договором поставки № 125';

Future<ScreenHarness> _pump(WidgetTester tester, Widget child) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: Align(alignment: Alignment.topLeft, child: child),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester);
}

Widget _cell(String id, String text, {double width = 60}) => Semantics(
  identifier: id,
  container: true,
  child: SizedBox(
    width: width,
    child: Text(text, maxLines: 1, overflow: TextOverflow.ellipsis),
  ),
);

void main() {
  testWidgets('a text cut by maxLines, by the width or by the height is '
      'found; a text that fits is not', (tester) async {
    final screen = await _pump(
      tester,
      const Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 80,
            child: Text(_long, maxLines: 1, overflow: TextOverflow.ellipsis),
          ),
          SizedBox(
            width: 80,
            child: Text(
              'Сума до сплати',
              softWrap: false,
              overflow: TextOverflow.clip,
            ),
          ),
          SizedBox(width: 80, height: 14, child: Text(_long)),
          SizedBox(width: 400, child: Text('1 440,00')),
        ],
      ),
    );
    final cut = screen.clippedTexts();
    expect(cut.map((c) => c.kind), [
      ClipKind.lines,
      ClipKind.width,
      ClipKind.height,
    ]);
    expect(cut.first.text, _long);
    expect(cut.first.ellipsis, isTrue);
    expect(cut[1].ellipsis, isFalse);
    expect(cut.map((c) => c.text), isNot(contains('1 440,00')));
    expect(cut.first.toString(), contains('обрізано «…»'));
  });

  testWidgets('a cell and a column header cut with «…» are ellipsized cells '
      'with their place; a cut text outside a table is not', (tester) async {
    final screen = await _pump(
      tester,
      Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _cell('grid:sales/0/amount', '1 234 567,89'),
          _cell('grid:sales/1/amount', '5,00', width: 200),
          _cell('table:goods/0/field:item', _long),
          const SizedBox(width: 40, child: GridHeaderLabel('Сума з ПДВ, грн')),
          const SizedBox(
            width: 60,
            child: Text(_long, maxLines: 1, overflow: TextOverflow.ellipsis),
          ),
        ],
      ),
    );
    final cells = screen.ellipsizedCells();
    expect(cells.map((c) => c.place), [
      'grid:sales/0/amount',
      'table:goods/0/field:item',
      'header:Сума з ПДВ, грн',
    ]);
    expect(cells.last.header, isTrue);
    expect(screen.clippedTexts(), hasLength(4));
  });
}
