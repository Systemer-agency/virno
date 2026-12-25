import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

Widget _wide(Widget child) => SizedBox(width: 420, child: child);

void main() {
  group('SignalTile', () {
    testWidgets('the name, the number and the sentence', (tester) async {
      final screen = await pumpComponent(
        tester,
        _wide(
          SignalTile(
            label: 'Непроведені документи',
            count: 3,
            text: 'чернетки за листопад 2026',
            onPressed: () {},
          ),
        ),
      );
      final tile = screen.first(SignalTileHarness.kind);
      expect(tile.state, SignalTileState.value);
      expect(tile, showsText('Непроведені документи'));
      expect(tile.number, '3');
      expect(tile.sentence, 'чернетки за листопад 2026');
      expect(tile.height, greaterThanOrEqualTo(DsWorkspace.signalLineHeight));
      expect(
        tile.semanticLabel,
        'Непроведені документи: 3. чернетки за листопад 2026',
      );
    });

    testWidgets('a click, Enter and Space open what it counts; Shift+F1 and '
        '«ⓘ» tell what it counts', (tester) async {
      var opened = 0;
      var explained = 0;
      final screen = await pumpComponent(
        tester,
        _wide(
          SignalTile(
            label: 'ПН не зареєстровано',
            count: 2,
            text: 'строк реєстрації — до 15.12.2026',
            tone: StatusTone.error,
            explain: 'Строк — п. 201.10 ПКУ.',
            onPressed: () => opened++,
            onExplain: () => explained++,
            semanticsId: 'tile:signal.vat',
          ),
        ),
      );
      final tile = screen.first(SignalTileHarness.kind);
      expect(tile.tone, StatusTone.error);
      expect(screen.semanticsIds, contains('tile:signal.vat'));
      await tile.click();
      expect(opened, 1);
      await tile.focus();
      await screen.keys.enter();
      expect(opened, 2);
      await screen.keys.press(LogicalKeyboardKey.space);
      expect(opened, 3);
      await screen.keys.shift(LogicalKeyboardKey.f1);
      expect(explained, 1);
      expect(tile.explainButton, showsTooltip('Строк — п. 201.10 ПКУ.'));
      await tile.explainButton.tap();
      expect(explained, 2);
      expect(opened, 3);
    });

    testWidgets('failed: the reason in a tooltip, «Повторити» for it alone, '
        'it does not open', (tester) async {
      var retried = 0;
      var opened = 0;
      final screen = await pumpComponent(
        tester,
        _wide(
          SignalTile(
            label: 'Рахунки без оплати',
            failure: 'Не вдалося порахувати: база зайнята',
            onRetry: () => retried++,
            onPressed: () => opened++,
          ),
        ),
      );
      final tile = screen.first(SignalTileHarness.kind);
      expect(tile.state, SignalTileState.failed);
      expect(tile.sentence, 'Не вдалося порахувати');
      expect(tile, showsTooltip('Не вдалося порахувати: база зайнята'));
      expect(tile.number, isNull);
      await tile.retryButton.tap();
      expect(retried, 1);
      await tile.click();
      expect(opened, 0);
    });

    testWidgets('fewer motions: the number of a failed tile comes at once', (
      tester,
    ) async {
      final count = ValueNotifier<int?>(null);
      addTearDown(count.dispose);
      final screen = await pumpComponent(
        tester,
        MediaQuery(
          data: const MediaQueryData(disableAnimations: true),
          child: _wide(
            ValueListenableBuilder<int?>(
              valueListenable: count,
              builder: (context, n, _) => SignalTile(
                label: 'Непроведені документи',
                count: n,
                failure: n == null ? 'збій' : null,
              ),
            ),
          ),
        ),
        settle: false,
      );
      await tester.pump();
      count.value = 4;
      await tester.pump();
      final tile = screen.first(SignalTileHarness.kind);
      expect(tile.number, '4');
    });

    test('the number: groups of three digits, above 9 999 — «9 999+»', () {
      expect(SignalTile.countText(7), '7');
      expect(SignalTile.countText(1234), '1\u00a0234');
      expect(SignalTile.countText(9999), '9\u00a0999');
      expect(SignalTile.countText(10000), '9\u00a0999+');
    });

    testWidgets('a row of a phone: a finger\'s height, «›», the badge grows '
        'for «9 999+», the name in two lines at most', (tester) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 336,
          child: SignalTile(
            label:
                'Податкові накладні, не зареєстровані в ЄРПН у строк, '
                'установлений п. 201.10 ПКУ, за всіма покупцями розділу',
            count: 12000,
            text: 'прострочено 1, найближчий строк — 15.12.2026',
            explain: 'Строк реєстрації — п. 201.10 ПКУ',
            onExplain: () {},
            onPressed: () {},
            row: true,
          ),
        ),
        window: const Size(360, 800),
      );
      final tile = screen.first(SignalTileHarness.kind);
      expect(tile.height, greaterThanOrEqualTo(DsWorkspace.touchRow));
      expect(tile.number, '9\u00a0999+');
      expect(tile.hasChevron, isTrue);
      expect(tile.nameMaxLines, 2);
      expect(
        tile.explainButton.size,
        const Size.square(DsSize.iconButtonDense),
      );
    });
  });
}
