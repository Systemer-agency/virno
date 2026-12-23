// Tests `MatchText`: the parts a search found are highlighted the same way in
// every list of the client, with the found letters in bold on the tertiary
// container fill and the rest of the text unchanged.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the query highlights the starts of the words it was found '
      'by', (tester) async {
    final screen = await pumpComponent(
      tester,
      Column(
        children: [
          MatchText.query(
            'Звіт служби доставки',
            'звітдос',
            key: const Key('fuzzy'),
          ),
          MatchText.query(
            'Звіт служби доставки',
            'звітдос',
            fuzzy: false,
            key: const Key('strict'),
          ),
          MatchText.query(
            'Облікова політика',
            'ОБЛІК',
            key: const Key('prefix'),
          ),
          MatchText.query('Каса', 'банк', key: const Key('none')),
        ],
      ),
    );
    MatchTextHarness at(String key) =>
        screen.byKey(MatchTextHarness.kind, Key(key));

    final fuzzy = at('fuzzy');
    expect(fuzzy.text, 'Звіт служби доставки');
    expect(fuzzy.marked, ['Звіт', 'дос']);
    // Without the loose ranks the row of a server's search shows only the
    // parts of words: «звітдос» is not one.
    expect(at('strict').marked, isEmpty);
    expect(at('prefix').marked, ['Облік']);
    expect(at('none').text, 'Каса');
    expect(at('none').marked, isEmpty);
  });

  testWidgets('the look of a found part comes from the theme', (tester) async {
    final screen = await pumpComponent(
      tester,
      MatchText.query('Склад', 'склд', key: const Key('m')),
    );
    final m = screen.byKey(MatchTextHarness.kind, const Key('m'));
    expect(m.marked, ['Скл', 'д']);
    final scheme = m.colorScheme;
    expect(m.markStyle?.backgroundColor, scheme.tertiaryContainer);
    expect(m.markStyle?.color, scheme.onTertiaryContainer);
    expect(m.markStyle?.fontWeight, DsFontWeight.strong);
  });

  // In every theme a list's selection colour is as light as the tertiary
  // container, so on the row under the cursor the found part takes the strong
  // tertiary fill; otherwise only its weight would mark it.
  testWidgets('on the row under the cursor the found part is strong', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      Column(
        children: [
          MatchText.query('Склад', 'скл', selected: true, key: const Key('s')),
          MatchText.query('Склад', 'скл', key: const Key('p')),
        ],
      ),
    );
    final selected = screen.byKey(MatchTextHarness.kind, const Key('s'));
    final plain = screen.byKey(MatchTextHarness.kind, const Key('p'));
    final scheme = selected.colorScheme;
    expect(selected.marked, ['Скл']);
    expect(selected.markStyle?.backgroundColor, scheme.tertiary);
    expect(selected.markStyle?.color, scheme.onTertiary);
    expect(selected.markStyle?.fontWeight, DsFontWeight.strong);
    expect(plain.markStyle?.backgroundColor, scheme.tertiaryContainer);
  });

  testWidgets('ranges out of the text or overlapping are skipped', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const MatchText('Каса', ranges: [(0, 2), (1, 3), (3, 9)], key: Key('m')),
    );
    final m = screen.byKey(MatchTextHarness.kind, const Key('m'));
    expect(m.text, 'Каса');
    expect(m.marked, ['Ка']);
  });

  testWidgets('a long text keeps its lines and is cut with «…»', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 120,
        child: MatchText.query(
          'Оборотно-сальдова відомість за рахунком',
          'осв',
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          key: const Key('m'),
        ),
      ),
    );
    final m = screen.byKey(MatchTextHarness.kind, const Key('m'));
    expect(m.isCut, isTrue);
    expect(m.marked, ['О', 'с', 'в']);
  });
}
