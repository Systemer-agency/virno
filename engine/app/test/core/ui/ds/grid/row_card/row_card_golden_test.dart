// Checks the look of row cards on a phone (390×844, «virno»), drawn with
// the client's real fonts: the switch «Таблиця / Картки», collapsed cards of a
// tabular section (the current one, a long name, an error), the expanded card
// of the current row with its commands and form, and journal cards with the
// state icon and a row marked for deletion. The result is compared to
// `goldens/row_card_phone.png` next to this file.
//
// Like the theme goldens (test/core/theme/goldens/), the image is made and
// compared on Linux only; after a deliberate change of the look, run
// `flutter test --update-goldens test/core/ui/ds/grid/row_card/`.
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

Future<void> _loadAppFonts() async {
  final manifest =
      jsonDecode(await rootBundle.loadString('FontManifest.json')) as List;
  for (final family in manifest.cast<Map<String, Object?>>()) {
    final loader = FontLoader(family['family']! as String);
    for (final font
        in (family['fonts']! as List).cast<Map<String, Object?>>()) {
      loader.addFont(rootBundle.load(font['asset']! as String));
    }
    await loader.load();
  }
}

const _goods = [
  RowCardColumn(
    label: 'Номенклатура',
    kind: RowCardKind.reference,
    required: true,
  ),
  RowCardColumn(label: 'Кількість', kind: RowCardKind.number, required: true),
  RowCardColumn(label: 'Од.'),
  RowCardColumn(label: 'Ціна', kind: RowCardKind.money, required: true),
  RowCardColumn(label: 'Сума', kind: RowCardKind.money, total: true),
  RowCardColumn(label: 'Ставка ПДВ'),
  RowCardColumn(label: 'ПДВ', kind: RowCardKind.money, total: true),
  RowCardColumn(label: 'Усього', kind: RowCardKind.money, total: true),
];

const _goodsRows = [
  [
    'Папір офісний А4',
    '10',
    'пач',
    '150,00',
    '1 500,00',
    '20%',
    '300,00',
    '1 800,00',
  ],
  [
    'Картридж до лазерного принтера HP LaserJet Pro M404dn (оригінал)',
    '2',
    'шт',
    '3 250,00',
    '6 500,00',
    '20%',
    '1 300,00',
    '7 800,00',
  ],
  ['Ручка кулькова синя', '', 'шт', '12,50', '', '20%', '', ''],
  ['Степлер', '1', 'шт', '420,00', '420,00', '20%', '84,00', '504,00'],
];

const _journal = [
  RowCardColumn(label: 'Стан', place: RowCardPlace.state),
  RowCardColumn(label: 'Номер', title: true),
  RowCardColumn(label: 'Дата', kind: RowCardKind.date, title: true),
  RowCardColumn(label: 'Контрагент', kind: RowCardKind.reference),
  RowCardColumn(label: 'Сума', kind: RowCardKind.money),
  RowCardColumn(label: 'Коментар'),
];

const _journalRows = [
  ['', 'ВН-000124', '24.11.2026', 'ТОВ «Альфа-Постач»', '9 600,00', ''],
  [
    '',
    'ВН-000125',
    '25.11.2026',
    'ФОП Петренко О. В.',
    '504,00',
    'Позначено на вилучення',
  ],
];

Widget _screen() {
  final goods = RowCardSpec.of(_goods, rowNumber: true);
  final journal = RowCardSpec.of(_journal);
  return SizedBox(
    width: 390,
    child: Builder(
      builder: (context) {
        final scheme = Theme.of(context).colorScheme;
        final grid = GridStyle.of(context);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.all(DsSpace.md),
              child: Row(
                children: [
                  Expanded(child: Text('Товари', style: DsText.title(context))),
                  GridLayoutToggle(choice: GridLayoutChoice(), width: 390),
                ],
              ),
            ),
            for (var r = 0; r < 3; r++)
              RowCard(
                spec: goods,
                valueOf: (i) => _goodsRows[r][i],
                number: r + 1,
                position: r,
                selected: r == 0,
                error: r == 2,
                status: r == 2
                    ? Icon(DsIcons.error, color: scheme.error)
                    : null,
              ),
            Padding(
              padding: const EdgeInsets.all(DsSpace.xs),
              child: RowCard(
                spec: goods,
                valueOf: (i) => _goodsRows[3][i],
                number: 4,
                expanded: true,
                actions: [
                  for (final (id, tip, icon) in const [
                    ('row-copy', 'Копіювати (F9)', DsIcons.copy),
                    ('row-up', 'Вгору (Ctrl+↑)', DsIcons.arrowUp),
                    ('row-down', 'Вниз (Ctrl+↓)', DsIcons.arrowDown),
                    ('row-delete', 'Видалити (Del)', DsIcons.delete),
                  ])
                    RowCardAction(
                      id: id,
                      tooltip: tip,
                      icon: icon,
                      onPressed: () {},
                    ),
                ],
                body: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (var i = 0; i < _goods.length; i++)
                      Padding(
                        padding: const EdgeInsets.only(bottom: DsSpace.sm),
                        child: DsReadOnlyField(
                          label: _goods[i].label,
                          text: _goodsRows[3][i],
                        ),
                      ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: DsSpace.xl),
            for (var r = 0; r < _journalRows.length; r++)
              RowCard(
                spec: journal,
                valueOf: (i) => _journalRows[r][i],
                position: r,
                status: Icon(
                  r == 0 ? DsIcons.check : DsIcons.delete,
                  color: scheme.onSurfaceVariant,
                ),
                textStyle: r == 1 ? grid.deletedRowText : null,
              ),
          ],
        );
      },
    ),
  );
}

void main() {
  final skip = !Platform.isLinux;

  setUpAll(_loadAppFonts);

  testWidgets(
    'row cards on a phone',
    skip: skip,
    variant: TargetPlatformVariant.only(TargetPlatform.linux),
    (tester) async {
      // Taller than a phone, so that every kind of card is in the picture.
      tester.view.physicalSize = Size(WindowSize.phone.width, 920);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      // Without the debug banner over the switch.
      await tester.pumpWidget(
        MaterialApp(
          debugShowCheckedModeBanner: false,
          theme: AppTheme.of(),
          home: Scaffold(
            body: Align(alignment: Alignment.topLeft, child: _screen()),
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      await screen.settle();
      expect(screen.all(RowCardHarness.kind), hasLength(6));
      await expectLater(
        screen.image,
        matchesGoldenFile('goldens/row_card_phone.png'),
      );
    },
  );
}
