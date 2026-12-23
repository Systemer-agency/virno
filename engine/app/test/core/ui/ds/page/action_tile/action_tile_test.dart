import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  group('ActionTile', () {
    testWidgets('a compact cell: the name on up to two lines and the key, '
        'the line under the name in the tooltip; a click, Enter and Space '
        'run it', (tester) async {
      var runs = 0;
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 220,
          child: InputModeScope(
            child: ActionTile(
              label: 'Реалізація товарів і послуг',
              hint: 'видаткова накладна, акт',
              shortcut: '1',
              semanticsId: 'tile:create.sale',
              onPressed: () => runs++,
            ),
          ),
        ),
      );
      final tile = screen.first(ActionTileHarness.kind);
      expect(tile, showsText('Реалізація товарів і послуг'));
      expect(
        tile.tooltip,
        'Реалізація товарів і послуг — видаткова накладна, акт',
      );
      expect(tile.shownKey, '1');
      expect(
        tile.semanticLabel,
        'Створити: Реалізація товарів і послуг, клавіша 1',
      );
      expect(screen.semanticsIds, contains('tile:create.sale'));
      // Squarer than a button of a toolbar; not a card
      expect(tile.height, inInclusiveRange(DsWorkspace.actionHeight, 48));
      expect(tile.size.width, 220);
      expect(tile.nameMaxLines, DsWorkspace.actionGridLines);

      await tile.click();
      expect(runs, 1);
      await tile.focus();
      await screen.keys.enter();
      expect(runs, 2);
      await screen.keys.press(LogicalKeyboardKey.space);
      expect(runs, 3);
    });

    testWidgets('a finger: no key on the card and none in its label', (
      tester,
    ) async {
      var runs = 0;
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 220,
          child: InputModeScope(
            child: ActionTile(
              label: 'Рахунок покупцю',
              shortcut: '2',
              onPressed: () => runs++,
            ),
          ),
        ),
      );
      final tile = screen.first(ActionTileHarness.kind);
      await tile.touch();
      expect(runs, 1);
      expect(tile.shownKey, isNull);
      expect(tile, hidesText('2'));
      expect(tile.semanticLabel, 'Створити: Рахунок покупцю');
    });

    testWidgets('narrower than its name: two lines ending with «…»; the '
        'whole name is in the tooltip and in the label read aloud', (
      tester,
    ) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 220,
          child: ActionTile(
            label:
                'Оцінка сумнівної дебіторської заборгованості за методом '
                'класифікації',
            hint: 'резерв сумнівних боргів',
            shortcut: '4',
            onPressed: () {},
          ),
        ),
      );
      final tile = screen.first(ActionTileHarness.kind);
      expect(tile.height, inInclusiveRange(DsWorkspace.actionHeight, 48));
      expect(tile.nameMaxLines, DsWorkspace.actionGridLines);
      expect(tile.isNameCut, isTrue);
      expect(tile.tooltip, startsWith('Оцінка сумнівної дебіторської'));
      expect(tile.semanticLabel, contains('за методом класифікації'));
    });

    testWidgets('the first action is tonal, the others are quiet', (
      tester,
    ) async {
      final screen = await pumpComponent(
        tester,
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            SizedBox(
              width: DsWorkspace.actionTileMinWidth,
              child: ActionTile(
                key: const Key('a'),
                label: 'Реалізація',
                primary: true,
                onPressed: () {},
              ),
            ),
            SizedBox(
              width: DsWorkspace.actionTileMinWidth,
              child: ActionTile(
                key: const Key('b'),
                label: 'Рахунок',
                onPressed: () {},
              ),
            ),
          ],
        ),
      );
      final tiles = screen.all(ActionTileHarness.kind);
      expect(tiles[0].isPrimary, isTrue);
      expect(tiles[1].isPrimary, isFalse);
    });

    // The «Створити» grid uses fewer columns when a name would not fit, so the
    // space it assumes around a name must equal what the cell actually leaves;
    // otherwise a name that fits would cost a column.
    for (final (key, icon) in const [
      ('1', true),
      ('4', false),
      (null, false),
      (null, true),
    ]) {
      for (final scale in const [1.0, 2.0]) {
        testWidgets('the room the grid reckons around the name is what the '
            'cell leaves (key $key, icon $icon, text ×$scale)', (tester) async {
          final screen = await pumpComponent(
            tester,
            MediaQuery.withClampedTextScaling(
              minScaleFactor: scale,
              maxScaleFactor: scale,
              child: SizedBox(
                width: 260,
                child: ActionTile(
                  label: 'Нарахування за першу половину місяця',
                  shortcut: key,
                  showIcon: icon,
                  primary: icon,
                  onPressed: () {},
                ),
              ),
            ),
          );
          final tile = screen.first(ActionTileHarness.kind);
          expect(
            tile.reckonedRoomAroundName,
            moreOrLessEquals(tile.roomAroundName, epsilon: 0.01),
          );
        });
      }
    }
  });
}
