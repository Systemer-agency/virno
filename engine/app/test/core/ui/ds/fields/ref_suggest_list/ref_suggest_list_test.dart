// Tests `RefSuggestList`, the list under a reference field: up to eight matches
// and two permanent rows, «Створити «текст»» and «Відкрити список».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _rows = [
  RefSuggestion(id: '1', display: 'ТОВ «Альфа»', detail: '00001 · 41111115'),
  RefSuggestion(id: '2', display: 'ТОВ «Бета»', detail: '00002'),
];

void main() {
  testWidgets('matches, then «Створити «текст»» and «Відкрити список»', (
    tester,
  ) async {
    final clicked = <String>[];
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 400,
        child: RefSuggestList(
          rows: _rows,
          cursor: 0,
          query: 'тов',
          loading: false,
          canCreate: true,
          total: 12,
          onRow: (i) => clicked.add('row $i'),
          onCreate: () => clicked.add('create'),
          onOpenList: () => clicked.add('all'),
        ),
      ),
    );
    final list = screen.single(RefSuggestListHarness.kind);
    expect(list.rows, ['ТОВ «Альфа»', 'ТОВ «Бета»']);
    expect(list.details.first, '00001 · 41111115');
    // The part that matches the typed text is highlighted in every match.
    expect(list.marked, [
      ['ТОВ'],
      ['ТОВ'],
    ]);
    expect(list.cursor, 0);
    expect(list.createLabel, 'Створити «тов»');
    // Not every match fits, so the row shows how many there are.
    expect(list.openListLabel, 'Відкрити список · 12');
    expect(list.status, isNull);
    expect(list, showsText('Ins'));
    expect(list, showsText('F4'));

    await list.clickRow('ТОВ «Бета»');
    await list.clickCreate();
    await list.clickOpenList();
    expect(clicked, ['row 1', 'create', 'all']);
  });

  testWidgets('nothing found: the cursor may stand on «Створити»; a catalog '
      'that cannot create shows only «Відкрити список»', (tester) async {
    final screen = await pumpComponent(
      tester,
      Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(
            width: 400,
            child: RefSuggestList(
              key: const ValueKey('ref-suggest:a'),
              rows: const [],
              cursor: 0,
              query: 'Нова фірма',
              loading: false,
              canCreate: true,
              onRow: (_) {},
              onCreate: () {},
              onOpenList: () {},
            ),
          ),
          SizedBox(
            width: 400,
            child: RefSuggestList(
              key: const ValueKey('ref-suggest:b'),
              rows: const [],
              cursor: 0,
              query: '',
              loading: false,
              canCreate: false,
              onRow: (_) {},
              onOpenList: () {},
            ),
          ),
        ],
      ),
    );
    final a = screen.refSuggest('a');
    expect(a.status, 'Нічого не знайдено');
    expect(a.cursorOnCreate, isTrue);
    expect(a.createLabel, 'Створити «Нова фірма»');
    final b = screen.refSuggest('b');
    expect(b.canCreate, isFalse);
    expect(b.cursorOnOpenList, isTrue);
    expect(b.openListLabel, 'Відкрити список');
  });

  // In a theme without shadows (`flatOverlays`) the list would blend into the
  // rows under it, so it is filled with the theme's `overlay` role, which in
  // «Вечірня» is lighter than the page.
  for (final variant in AppThemeVariant.values) {
    testWidgets(
      '«${variant.label}»: the list is filled with the overlay role',
      (tester) async {
        final screen = await pumpComponent(
          tester,
          SizedBox(
            width: 400,
            child: RefSuggestList(
              rows: _rows,
              cursor: 0,
              query: 'тов',
              loading: false,
              canCreate: false,
              onRow: (_) {},
              onCreate: () {},
              onOpenList: () {},
            ),
          ),
          theme: AppTheme.of(variant),
        );
        final list = screen.single(RefSuggestListHarness.kind);
        expect(list.fill, variant.spec.colors.overlay);
        if (variant.spec.shape.flatOverlays &&
            variant.spec.shape.elevationMenu == 0) {
          expect(list.fill, isNot(variant.spec.scheme.surface));
        }
      },
    );
  }

  // The server finds by parts of words; the loose ranks of the
  // client are not shown, so no letters light up that the server did not
  // find by.
  testWidgets('only the parts of words the server finds by are '
      'highlighted', (tester) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 400,
        child: RefSuggestList(
          rows: const [
            RefSuggestion(id: '1', display: 'ТОВ «Альфа»'),
            RefSuggestion(id: '2', display: '361 Розрахунки з покупцями'),
          ],
          cursor: 0,
          query: 'альф',
          loading: false,
          canCreate: false,
          onRow: (_) {},
          onOpenList: () {},
        ),
      ),
    );
    final list = screen.single(RefSuggestListHarness.kind);
    expect(list.marked, [
      ['Альф'],
      <String>[],
    ]);
  });

  // The selection colour of the row under the cursor is as light as the usual
  // fill of a found part, so on that row the found part takes the strong fill
  // and still shows.
  testWidgets('the found part shows on the row under the cursor', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 400,
        child: RefSuggestList(
          rows: const [
            RefSuggestion(id: '1', display: 'ТОВ «Альфа»'),
            RefSuggestion(id: '2', display: 'ТОВ «Бета»'),
          ],
          cursor: 1,
          query: 'тов',
          loading: false,
          canCreate: false,
          onRow: (_) {},
          onOpenList: () {},
        ),
      ),
    );
    final list = screen.single(RefSuggestListHarness.kind);
    final scheme = list.colorScheme;
    expect(list.markFills, [scheme.tertiaryContainer, scheme.tertiary]);
  });
}
