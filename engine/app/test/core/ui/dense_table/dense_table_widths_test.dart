// The measured columns of a `DenseTable` in the font of the program (a square of
// the test font has one width in every weight): what a builder draws around or
// instead of the text of the cell, a pill or a value in bold, is not cut.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';

void main() {
  testWidgets('a state in a pill and a value in bold are whole beside the '
      'columns of words', (tester) async {
    await loadAppFonts();
    await tester.pumpWidget(
      MaterialApp(
        theme: AppTheme.of(),
        home: Scaffold(
          body: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 460,
              child: DenseTable<int>(
                key: const Key('grid'),
                rows: const [0, 1],
                maxVisibleRows: 2,
                columns: [
                  GridColumn(
                    id: 'party',
                    label: 'Контрагент',
                    value: (r) => 'Товариство з довгою назвою, філія $r',
                  ),
                  GridColumn(
                    id: 'state',
                    role: ColumnRole.status,
                    label: 'Стан',
                    value: (r) => 'Зареєстровано',
                    builder: (_, r) => const StatusPill(
                      tone: StatusTone.success,
                      icon: Icons.verified_outlined,
                      label: 'Зареєстровано',
                    ),
                  ),
                  GridColumn(
                    id: 'left',
                    role: ColumnRole.code,
                    strong: true,
                    label: 'Строк',
                    value: (r) => 'прострочено на 7$r дн.',
                    builder: (_, r) => Text(
                      'прострочено на 7$r дн.',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontWeight: DsFontWeight.strong),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    final grid = ScreenHarness(tester).first(DenseTableHarness.kind);
    expect(
      {for (final t in grid.clippedTexts()) t.text},
      {
        'Товариство з довгою назвою, філія 0',
        'Товариство з довгою назвою, філія 1',
      },
    );
  });

  // A card that takes a share of the page is 366⅔ px wide, and the least widths
  // of the columns are whole pixels.
  testWidgets('a part of a pixel does not push the last column over the edge', (
    tester,
  ) async {
    Future<DenseTableHarness> pump(double width) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          home: Scaffold(
            body: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: width,
                child: DenseTable<int>(
                  key: const Key('grid'),
                  rows: const [0],
                  maxVisibleRows: 1,
                  columns: [
                    for (var c = 0; c < 4; c++)
                      GridColumn(
                        id: 'c$c',
                        role: ColumnRole.code,
                        label: 'К$c',
                        value: (r) => 'значення $c',
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      return ScreenHarness(tester).first(DenseTableHarness.kind);
    }

    // The least width of the table: the one it scrolls at.
    final least = (await pump(100)).cell(0, 'К0').rect.width * 4;
    final grid = await pump(least - 1 / 3);
    expect(tester.takeException(), isNull);
    expect(grid.scrollsHorizontally, isFalse);
    expect(
      grid.cell(0, 'К3').rect.right,
      lessThanOrEqualTo(grid.rect.right + 0.01),
    );
  });

  test('only a part of a pixel is taken from the widest column', () {
    expect(trimSlack([100, 60], 159.75, 0.5), [99.75, 60]);
    expect(trimSlack([100, 60], 160, 0.5), [100, 60]);
    expect(trimSlack([100, 60], 170, 0.5), [100, 60]);
    // Really wider: it scrolls.
    expect(trimSlack([100, 60], 150, 0.5), [100, 60]);
  });
}
