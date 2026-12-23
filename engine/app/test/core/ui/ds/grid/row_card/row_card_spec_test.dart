// Tests `RowCardSpec.of`: what a collapsed card shows, derived from the column
// descriptions alone. The column sets are synthetic and name no module type by
// its code.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';

typedef _Places = ({
  List<String> title,
  String? amount,
  List<String> detail,
  List<String> state,
});

_Places _places(RowCardSpec s) => (
  title: [for (final i in s.title) s.columns[i].label],
  amount: s.amount == null ? null : s.columns[s.amount!].label,
  detail: [for (final i in s.detail) s.columns[i].label],
  state: [for (final i in s.state) s.columns[i].label],
);

/// Records compare their lists by identity: compare what they print.
void _same(Object? actual, Object? expected) => expect('$actual', '$expected');

const _ref = RowCardKind.reference;
const _money = RowCardKind.money;
const _number = RowCardKind.number;
const _date = RowCardKind.date;

/// The lines of a tabular section of goods: a required reference, the
/// quantity and the price, three totalled amounts.
const _goods = [
  RowCardColumn(label: 'Номенклатура', kind: _ref, required: true),
  RowCardColumn(label: 'Кількість', kind: _number, required: true),
  RowCardColumn(label: 'Ціна', kind: _money, required: true),
  RowCardColumn(label: 'Сума', kind: _money, total: true),
  RowCardColumn(label: 'Ставка'),
  RowCardColumn(label: 'ПДВ', kind: _money, total: true),
  RowCardColumn(label: 'Усього', kind: _money, total: true),
];

void main() {
  test('a tabular section: the required reference, «Усього», quantity × '
      'price', () {
    final spec = RowCardSpec.of(_goods, rowNumber: true);
    _same(_places(spec), (
      title: ['Номенклатура'],
      amount: 'Усього',
      detail: ['Кількість', 'Ціна'],
      state: <String>[],
    ));
    expect(spec.rowNumber, isTrue);
    const values = [
      'Папір А4',
      '2',
      '150,00',
      '300,00',
      '20%',
      '60,00',
      '360,00',
    ];
    final c = spec.contentOf((i) => values[i]);
    expect(c.titleText, 'Папір А4');
    expect(c.amountText, '360,00');
    expect(c.detailText, '2 × 150,00');
  });

  test('a journal: the number and the date make the title, the state is '
      'placed by the grid, the rest is the second line', () {
    final spec = RowCardSpec.of(const [
      RowCardColumn(label: '', place: RowCardPlace.state),
      RowCardColumn(label: 'Номер', title: true),
      RowCardColumn(label: 'Дата', kind: _date, title: true),
      RowCardColumn(label: 'Контрагент', kind: _ref),
      RowCardColumn(label: 'Сума', kind: _money),
      RowCardColumn(label: 'Коментар'),
    ]);
    _same(_places(spec), (
      title: ['Номер', 'Дата'],
      amount: 'Сума',
      // None of them is required or `summary`: the next ones in order.
      detail: ['Контрагент', 'Коментар'],
      state: [''],
    ));
    expect(spec.rowNumber, isFalse);
    const values = ['', 'ВН-15', '03.11.2026', 'ТОВ «Альфа»', '1 200,00', ''];
    final c = spec.contentOf((i) => values[i]);
    expect(c.titleText, 'ВН-15 · 03.11.2026');
    // An empty comment leaves no separator behind.
    expect(c.detailText, 'ТОВ «Альфа»');
  });

  test('22 columns: the title is the required reference wherever it '
      'stands, the amount the last totalled money, three required ones '
      'below', () {
    final columns = <RowCardColumn>[
      for (var i = 0; i < 22; i++)
        switch (i) {
          0 => const RowCardColumn(label: 'c0', kind: _date, required: true),
          1 => const RowCardColumn(label: 'c1', kind: _ref),
          5 => const RowCardColumn(label: 'c5', kind: _ref, required: true),
          20 => const RowCardColumn(label: 'c20', kind: _money, total: true),
          21 => const RowCardColumn(label: 'c21', kind: _money),
          _ when i.isEven => RowCardColumn(
            label: 'c$i',
            kind: i % 4 == 0 ? _money : _number,
            required: true,
            total: i % 4 == 0,
          ),
          _ => RowCardColumn(label: 'c$i', summary: i == 3),
        },
    ];
    final spec = RowCardSpec.of(columns, rowNumber: true);
    final p = _places(spec);
    expect(p.title, ['c5']);
    expect(p.amount, 'c20');
    expect(p.detail, ['c0', 'c2', 'c3']);
    expect(p.detail, hasLength(RowCardSpec.maxDetail));
  });

  test('without a reference the title is the first text column', () {
    final spec = RowCardSpec.of(const [
      RowCardColumn(label: 'Кількість', kind: _number),
      RowCardColumn(label: 'Опис'),
      RowCardColumn(label: 'Примітка'),
    ]);
    _same(_places(spec), (
      title: ['Опис'],
      amount: null,
      detail: ['Кількість', 'Примітка'],
      state: <String>[],
    ));
  });

  test('without money there is no amount, and money alone is never both '
      'the title and the amount', () {
    expect(
      RowCardSpec.of(const [
        RowCardColumn(label: 'Працівник', kind: _ref, required: true),
        RowCardColumn(label: 'Дні', kind: _number, required: true),
      ]).amount,
      isNull,
    );
    final money = RowCardSpec.of(const [
      RowCardColumn(label: 'Дт', kind: _money),
      RowCardColumn(label: 'Кт', kind: _money),
    ]);
    _same(_places(money), (
      title: ['Дт'],
      amount: 'Кт',
      detail: <String>[],
      state: <String>[],
    ));
  });

  test('an explicit place wins over the rule; hidden never shows', () {
    final spec = RowCardSpec.of(const [
      RowCardColumn(label: 'Номенклатура', kind: _ref, required: true),
      RowCardColumn(label: 'Код', place: RowCardPlace.title),
      RowCardColumn(label: 'Години', kind: _number, place: RowCardPlace.amount),
      RowCardColumn(label: 'Сума', kind: _money, total: true),
      RowCardColumn(label: 'Склад', place: RowCardPlace.detail),
      RowCardColumn(
        label: 'Рахунок',
        kind: _ref,
        required: true,
        place: RowCardPlace.hidden,
      ),
    ]);
    _same(_places(spec), (
      title: ['Код'],
      amount: 'Години',
      // The explicit one and the required reference the title left free.
      detail: ['Номенклатура', 'Склад'],
      state: <String>[],
    ));
  });

  test('the title of marked columns is cut to two; explicit ones are not', () {
    final marked = RowCardSpec.of(const [
      RowCardColumn(label: 'A', title: true),
      RowCardColumn(label: 'B', title: true),
      RowCardColumn(label: 'C', title: true),
    ]);
    _same(_places(marked).title, ['A', 'B']);
    _same(_places(marked).detail, ['C']);
    final explicit = RowCardSpec.of(const [
      RowCardColumn(label: 'A', place: RowCardPlace.title),
      RowCardColumn(label: 'B', place: RowCardPlace.title),
      RowCardColumn(label: 'C', place: RowCardPlace.title),
    ]);
    _same(_places(explicit).title, ['A', 'B', 'C']);
  });

  test('quantity × price only when the two stand side by side and both '
      'have a value', () {
    final spec = RowCardSpec.of(_goods);
    expect(
      spec
          .contentOf((i) => ['Папір', '', '150,00', '', '', '', ''][i])
          .detailText,
      '150,00',
    );
    expect(
      spec.contentOf((i) => ['Папір', '2', '', '', '', '', ''][i]).detailText,
      '2',
    );
    // A number after money is not a product.
    final reversed = RowCardSpec.of(const [
      RowCardColumn(label: 'Назва', title: true),
      RowCardColumn(label: 'Ціна', kind: _money, required: true),
      RowCardColumn(label: 'Кількість', kind: _number, required: true),
      RowCardColumn(label: 'Усього', kind: _money, total: true),
    ]);
    final c = reversed.contentOf((i) => ['x', '150,00', '2', '300,00'][i]);
    expect(c.detail, const [
      RowCardPart(1, '150,00'),
      RowCardPart(2, '2', separator: ' · '),
    ]);
    // An empty amount is no amount.
    expect(spec.contentOf((_) => '').amount, isNull);
  });

  test('no columns — an empty card', () {
    final spec = RowCardSpec.of(const []);
    _same(_places(spec), (
      title: <String>[],
      amount: null,
      detail: <String>[],
      state: <String>[],
    ));
    expect(spec.contentOf((_) => '').titleText, '');
  });

  test('the widths of the parts of a line: the short ones keep theirs', () {
    expect(RowCard.shareLine([40, 60], 200), [40, 60]);
    expect(RowCard.shareLine([40, 300], 200), [40, 160]);
    expect(RowCard.shareLine([300, 300], 200), [100, 100]);
    expect(RowCard.shareLine([20, 30, 400], 150), [20, 30, 100]);
    expect(RowCard.shareLine([50, 50], -10), [0, 0]);
  });
}
