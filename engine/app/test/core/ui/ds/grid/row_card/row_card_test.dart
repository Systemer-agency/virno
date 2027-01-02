// Tests `RowCard`, a grid row as a card. Collapsed, it is two lines of one
// fixed height with the amount on the right, never cut; expanded, it has the
// row's commands in its header and the form below. The card reports gestures,
// and the engine decides what they do. The columns are synthetic and name no
// module type by its code.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _columns = [
  RowCardColumn(
    label: 'Номенклатура',
    id: 'item',
    kind: RowCardKind.reference,
    required: true,
  ),
  RowCardColumn(
    label: 'Кількість',
    id: 'qty',
    kind: RowCardKind.number,
    required: true,
  ),
  RowCardColumn(
    label: 'Ціна',
    id: 'price',
    kind: RowCardKind.money,
    required: true,
  ),
  RowCardColumn(label: 'Склад', id: 'store'),
  RowCardColumn(
    label: 'Усього',
    id: 'total',
    kind: RowCardKind.money,
    total: true,
  ),
];

final _spec = RowCardSpec.of(_columns, rowNumber: true);

RowCard _card(
  List<String> values, {
  int? number = 1,
  bool expanded = false,
  bool selected = false,
  bool error = false,
  Widget? status,
  GlassIconData? picture,
  List<RowCardAction> actions = const [],
  Widget? body,
  VoidCallback? onTap,
  VoidCallback? onDoubleTap,
  GestureLongPressStartCallback? onLongPressStart,
  String? semanticsId,
  String? Function(int column)? cellId,
}) => RowCard(
  spec: _spec,
  valueOf: (i) => values[i],
  number: number,
  expanded: expanded,
  selected: selected,
  error: error,
  status: status,
  picture: picture,
  actions: actions,
  body: body,
  onTap: onTap,
  onDoubleTap: onDoubleTap,
  onLongPressStart: onLongPressStart,
  semanticsId: semanticsId,
  cellId: cellId,
);

Widget _phone(Widget child) => SizedBox(width: 390, child: child);

void main() {
  testWidgets('collapsed: the number, the title, the amount on the right, '
      'the second line, one fixed height', (tester) async {
    final screen = await pumpComponent(
      tester,
      _phone(_card(['Папір А4', '2', '150,00', 'Основний', '300,00'])),
      window: const Size(390, 844),
    );
    final card = screen.first(RowCardHarness.kind);
    expect(card.number, 1);
    expect(card.title, 'Папір А4');
    expect(card.amount, '300,00');
    expect(card.detail, '2 × 150,00');
    final places = card.places;
    expect(places.title, ['Номенклатура']);
    expect(places.amount, 'Усього');
    expect(places.detail, ['Кількість', 'Ціна']);
    expect(card.isExpanded, isFalse);
    expect(card.actions, isEmpty);
    expect(card.size.height, RowCard.collapsedHeight);
    expect(card.size.width, 390);
    final title = card.rectOfText('Папір А4');
    final amount = card.rectOfText('300,00');
    expect(amount.right, closeTo(390 - DsGrid.cellPaddingX, 0.5));
    expect(amount.top, title.top);
    expect(card.rectOfText('2').top, greaterThan(title.bottom));
    expect(card.rectOfText('1').right, lessThanOrEqualTo(title.left));
  });

  testWidgets('a card with a picture: the picture before the words, the state '
      'at the end of the second line, under the amount, not before the title', (
    tester,
  ) async {
    const state = Text('Чернетка');
    const values = ['Папір А4', '2', '150,00', 'Основний', '300,00'];
    final screen = await pumpComponent(
      tester,
      _phone(_card(values, status: state, picture: GlassIcons.docSale)),
      window: const Size(390, 844),
    );
    final card = screen.first(RowCardHarness.kind);
    final picture = card.first(GlassIconHarness.kind);
    final title = card.rectOfText('Папір А4');
    final amount = card.rectOfText('300,00');
    final word = card.rectOfText('Чернетка');
    expect(picture.picture, GlassIcons.docSale);
    expect(picture.rect.right, lessThanOrEqualTo(title.left));
    expect(word.top, greaterThanOrEqualTo(amount.bottom - 0.5));
    expect(word.right, closeTo(amount.right, 0.5));
    expect(card.size.height, RowCard.collapsedHeight);

    // Without a picture the state is before the title, as in a table part.
    await pumpComponent(
      tester,
      _phone(_card(values, status: state)),
      window: const Size(390, 844),
    );
    expect(
      card.rectOfText('Чернетка').right,
      lessThanOrEqualTo(card.rectOfText('Папір А4').left),
    );
  });

  testWidgets('a long title and second line are cut, the amount stays whole', (
    tester,
  ) async {
    const long =
        'Папір офісний білий А4 80 г/м² 500 аркушів у пачці, клас C, '
        'виробник «Світ паперу»';
    final screen = await pumpComponent(
      tester,
      _phone(
        _card([
          long,
          '1 250',
          '1 234 567,89',
          'Склад готової продукції № 3 на вулиці Довгій',
          '1 543 209 862,50',
        ]),
      ),
      window: const Size(390, 844),
    );
    final card = screen.first(RowCardHarness.kind);
    expect(card.size.height, RowCard.collapsedHeight);
    final amount = card.rectOfText('1 543 209 862,50');
    final title = card.rectOfText(long);
    expect(amount.right, lessThanOrEqualTo(390));
    expect(title.right, lessThanOrEqualTo(amount.left));
    // The quantity and the price are short: both stay whole on the line.
    expect(card.detail, '1 250 × 1 234 567,89');
    expect(card.rectOfText('1 250').right, lessThanOrEqualTo(390));
    expect(
      card.rectOfText('1 234 567,89').right,
      lessThanOrEqualTo(390 - DsGrid.cellPaddingX),
    );
  });

  testWidgets('the card reports a tap, a double tap and a long press', (
    tester,
  ) async {
    final got = <String>[];
    final screen = await pumpComponent(
      tester,
      _phone(
        Column(
          children: [
            _card(
              ['Папір', '1', '10,00', '', '10,00'],
              onTap: () => got.add('tap'),
              onLongPressStart: (_) => got.add('hold'),
            ),
            _card(
              ['Ручка', '1', '5,00', '', '5,00'],
              number: 2,
              onTap: () => got.add('tap 2'),
              onDoubleTap: () => got.add('double 2'),
            ),
          ],
        ),
      ),
    );
    final first = screen.first(RowCardHarness.kind);
    await first.touch();
    await first.touchAndHold();
    await first.click();
    // A slow click of the mouse is a click: the card expands.
    await first.clickAndHold();
    expect(got, ['tap', 'hold', 'tap', 'tap']);
    got.clear();
    await screen.last(RowCardHarness.kind).doubleTap();
    expect(got, ['double 2']);
  });

  testWidgets('expanded: the commands of the row in the header, the form '
      'under it, no amount and no second line', (tester) async {
    final pressed = <String>[];
    final screen = await pumpComponent(
      tester,
      _phone(
        _card(
          ['Папір А4', '2', '150,00', 'Основний', '300,00'],
          expanded: true,
          actions: [
            RowCardAction(
              id: 'row-copy',
              tooltip: 'Копіювати рядок',
              icon: DsIcons.copy,
              onPressed: () => pressed.add('copy'),
            ),
            RowCardAction(
              id: 'row-delete',
              tooltip: 'Видалити рядок',
              icon: DsIcons.delete,
              onPressed: () => pressed.add('delete'),
            ),
            const RowCardAction(
              id: 'row-up',
              tooltip: 'Вгору',
              icon: DsIcons.arrowUp,
              onPressed: null,
            ),
          ],
          body: const Column(
            children: [
              DsReadOnlyField(label: 'Кількість', text: '2'),
              DsReadOnlyField(label: 'Ціна', text: '150,00'),
            ],
          ),
        ),
      ),
      window: const Size(390, 844),
    );
    final card = screen.first(RowCardHarness.kind);
    expect(card.isExpanded, isTrue);
    expect(card.title, 'Папір А4');
    expect(card.amount, '');
    expect(card.detail, '');
    expect(card.hasText('300,00'), isFalse);
    expect(card.actions, ['row-copy', 'row-delete', 'row-up']);
    expect(card.action('row-up').isEnabled, isFalse);
    expect(card.action('row-delete').isDense, isTrue);
    await card.action('row-delete').tap();
    await card.action('row-copy').tap();
    expect(pressed, ['delete', 'copy']);
    // The form of the row is inside the card.
    expect(card.all(DsReadOnlyFieldHarness.kind), hasLength(2));
    expect(card.size.height, greaterThan(RowCard.collapsedHeight));
    // The title and the commands share the header line.
    final title = card.rectOfText('Папір А4');
    expect(card.action('row-up').rect.left, greaterThan(title.right - 1));
  });

  testWidgets('the state, the selection and the error are the engine\'s', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      _phone(
        Column(
          children: [
            _card(['Папір', '1', '1,00', '', '1,00'], selected: true),
            _card(
              ['Ручка', '1', '1,00', '', '1,00'],
              number: 2,
              error: true,
              status: const Icon(DsIcons.error),
            ),
          ],
        ),
      ),
    );
    final first = screen.first(RowCardHarness.kind);
    final second = screen.last(RowCardHarness.kind);
    expect(
      (first.isSelected, first.hasError, first.hasStatus),
      (true, false, false),
    );
    expect(
      (second.isSelected, second.hasError, second.hasStatus),
      (false, true, true),
    );
    expect(second.number, 2);
    // The error frame and the state icon take no height of their own.
    expect(second.size.height, RowCard.collapsedHeight);
    expect(
      second.rectOfText('Ручка').left,
      greaterThan(first.rectOfText('Папір').left),
    );
  });

  testWidgets('semantics: the card is its row, a part with a column id is '
      'its cell; a tabular section gives its own cell address', (tester) async {
    final semantics = tester.ensureSemantics();
    final screen = await pumpComponent(
      tester,
      _phone(
        Column(
          children: [
            _card([
              'Папір',
              '2',
              '150,00',
              'Основний',
              '300,00',
            ], semanticsId: 'grid:goods.list/0'),
            _card(
              ['Ручка', '1', '5,00', '', '5,00'],
              number: 2,
              semanticsId: 'table:goods/1',
              cellId: (i) => 'table:goods/1/field:${_columns[i].id}',
              expanded: true,
              actions: [
                RowCardAction(
                  id: 'row-delete',
                  tooltip: 'Видалити рядок',
                  icon: DsIcons.delete,
                  onPressed: () {},
                ),
              ],
            ),
          ],
        ),
      ),
    );
    expect(screen.hasId('grid:goods.list/0'), isTrue);
    expect(screen.hasId('grid:goods.list/0/item'), isTrue);
    expect(screen.hasId('grid:goods.list/0/total'), isTrue);
    expect(screen.hasId('grid:goods.list/0/qty'), isTrue);
    expect(screen.hasId('grid:goods.list/0/price'), isTrue);
    // Not on the card: no node.
    expect(screen.hasId('grid:goods.list/0/store'), isFalse);
    expect(screen.semanticsTextOf('grid:goods.list/0/total'), '300,00');
    expect(screen.semanticsTextOf('grid:goods.list/0/qty'), '2');
    expect(screen.hasId('table:goods/1'), isTrue);
    expect(screen.hasId('table:goods/1/field:item'), isTrue);
    expect(screen.hasId('action:row-delete'), isTrue);
    semantics.dispose();
  });
}
