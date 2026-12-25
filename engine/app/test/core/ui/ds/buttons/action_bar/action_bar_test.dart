// `ActionBar`: the commands in order at the start, [trailing] at the right
// edge of the bar.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the commands keep their order; trailing sits at the right', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      ActionBar(
        trailing: [
          ToolbarIconButton(
            icon: DsIcons.refresh,
            tooltip: 'Оновити (F5)',
            onPressed: () {},
          ),
        ],
        children: [
          FilledButton(onPressed: () {}, child: const Text('Записати')),
          OutlinedButton(onPressed: () {}, child: const Text('Відбір')),
        ],
      ),
    );
    final bar = screen.first(ActionBarHarness.kind);
    expect((bar.leadingCount, bar.trailingCount), (2, 1));
    expect(bar.labels.take(2), ['Записати', 'Відбір']);
    final [save, filter, refresh] = bar.buttons;
    expect(save.rect.right, lessThan(filter.rect.left));
    // The bar spans the window; the trailing command ends at its edge.
    expect(bar.size.width, 1280);
    expect(refresh.rect.right, greaterThan(1280 - 2 * DsSpace.xl));
    expect(refresh.tooltip, 'Оновити (F5)');
  });

  testWidgets('without trailing commands the bar is only their row', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      ActionBar(
        children: [
          FilledButton(onPressed: () {}, child: const Text('Записати')),
        ],
      ),
    );
    final bar = screen.first(ActionBarHarness.kind);
    expect(bar.trailingCount, 0);
    expect(bar.size.width, lessThan(400));
  });

  group('wrapping (Т13а п. 3)', () {
    Widget box(String key, double width) =>
        SizedBox(key: Key(key), width: width, height: DsSize.control);

    Future<ActionBarHarness> pumpBar(
      WidgetTester tester,
      double width,
      List<Widget> children,
    ) async {
      final screen = await pumpComponent(
        tester,
        Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: width,
            child: Align(
              alignment: Alignment.topLeft,
              child: ActionBar(children: children),
            ),
          ),
        ),
      );
      return screen.first(ActionBarHarness.kind);
    }

    testWidgets('a command of no width takes no gap beside it', (tester) async {
      final bar = await pumpBar(tester, 600, [
        box('a', 100),
        const SizedBox.shrink(),
        box('b', 100),
        const SizedBox.shrink(),
      ]);
      expect(bar.size.width, 100 + ActionBar.spacing + 100);
      expect(
        bar.boxOf(const Key('b')).left - bar.boxOf(const Key('a')).right,
        ActionBar.spacing,
      );
    });

    testWidgets('the last command does not stand alone on the last line: '
        'the one before it goes down with it', (tester) async {
      // With 160 + gap + 160 in a line of 360, «⋮» (40) does not fit beside
      // them.
      final bar = await pumpBar(tester, 360, [
        box('period', 160),
        box('help', 160),
        box('more', 40),
      ]);
      final period = bar.boxOf(const Key('period'));
      final help = bar.boxOf(const Key('help'));
      final more = bar.boxOf(const Key('more'));
      expect(help.top, greaterThan(period.top));
      expect(more.top, help.top);
      expect(more.left - help.right, ActionBar.spacing);
    });

    testWidgets('it stays alone when the one before it starts its own line '
        'or the two do not fit', (tester) async {
      var bar = await pumpBar(tester, 200, [box('wide', 180), box('more', 40)]);
      expect(
        bar.boxOf(const Key('more')).top,
        greaterThan(bar.boxOf(const Key('wide')).top),
      );
      bar = await pumpBar(tester, 300, [
        box('a', 100),
        box('b', 280),
        box('more', 40),
      ]);
      expect(
        bar.boxOf(const Key('more')).top,
        greaterThan(bar.boxOf(const Key('b')).top),
      );
    });

    testWidgets('lines that fit are as a wrap lays them', (tester) async {
      final bar = await pumpBar(tester, 400, [
        box('a', 100),
        box('b', 100),
        box('c', 100),
      ]);
      expect(bar.size, const Size(300 + 2 * ActionBar.spacing, DsSize.control));
      expect(bar.boxOf(const Key('c')).left, 200 + 2 * ActionBar.spacing);
    });
  });
}
