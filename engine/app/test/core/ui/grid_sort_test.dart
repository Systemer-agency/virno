// Tests the rules of sorting by several columns, kept in one place for every
// table: `DenseTable`, `ReportTable` and their menus.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/ui/grid_sort.dart';

const _a = GridSortKey('a');
const _b = GridSortKey('b');
const _c = GridSortKey('c');

void main() {
  group('a click', () {
    test('a new column sorts by it; the old keys follow', () {
      final byA = GridSort.cycle(null, 'a');
      expect(byA, const GridSort('a'));
      final byBA = GridSort.cycle(byA, 'b');
      expect(byBA, const GridSort('b', then: [_a]));
      expect(byBA!.rankOf('b'), 1);
      expect(byBA.rankOf('a'), 2);
      expect(byBA.rankOf('c'), isNull);
    });

    test('the first key turns over, then is dropped', () {
      const two = GridSort('b', then: [_a]);
      final desc = GridSort.cycle(two, 'b');
      expect(desc, const GridSort('b', ascending: false, then: [_a]));
      expect(GridSort.cycle(desc, 'b'), const GridSort('a'));
      expect(GridSort.cycle(const GridSort('a', ascending: false), 'a'), null);
    });

    test('a click on a next key makes it the first, ascending', () {
      const sort = GridSort('b', then: [GridSortKey('a', ascending: false)]);
      expect(GridSort.cycle(sort, 'a'), const GridSort('a', then: [_b]));
    });

    test('at most three keys: the oldest goes', () {
      var sort = GridSort.cycle(null, 'a');
      sort = GridSort.cycle(sort, 'b');
      sort = GridSort.cycle(sort, 'c');
      expect(sort, const GridSort('c', then: [_b, _a]));
      sort = GridSort.cycle(sort, 'd');
      expect(sort, const GridSort('d', then: [_c, _b]));
      expect(sort!.rankOf('d'), 1);
      expect(sort.rankOf('b'), 3);
    });

    test('single (a server-sorted table): one key only', () {
      const two = GridSort('b', then: [_a]);
      expect(GridSort.cycle(two, 'c', single: true), const GridSort('c'));
      expect(
        GridSort.cycle(two, 'b', single: true),
        const GridSort('b', ascending: false),
      );
      expect(
        GridSort.cycle(
          const GridSort('b', ascending: false),
          'b',
          single: true,
        ),
        isNull,
      );
      expect(two.single, const GridSort('b'));
    });
  });

  group('Shift+click', () {
    test('adds the column as the last key', () {
      final sort = GridSort.cycleAdded(const GridSort('a'), 'b');
      expect(sort, const GridSort('a', then: [_b]));
      expect(GridSort.cycleAdded(null, 'b'), const GridSort('b'));
    });

    test('a key turns over in its place, then is dropped', () {
      const sort = GridSort('a', then: [_b, _c]);
      final turned = GridSort.cycleAdded(sort, 'b');
      expect(
        turned,
        const GridSort('a', then: [GridSortKey('b', ascending: false), _c]),
      );
      expect(GridSort.cycleAdded(turned, 'b'), const GridSort('a', then: [_c]));
      expect(
        GridSort.cycleAdded(const GridSort('a', ascending: false), 'a'),
        isNull,
      );
    });

    test('with three keys the new one takes the place of the last', () {
      const sort = GridSort('a', then: [_b, _c]);
      expect(
        GridSort.cycleAdded(sort, 'd'),
        const GridSort('a', then: [_b, GridSortKey('d')]),
      );
    });
  });

  group('the menu «Сортувати за…»', () {
    test('a choice is the first key in its direction', () {
      expect(
        GridSort.pick(const GridSort('a'), 'b', false),
        const GridSort('b', ascending: false, then: [_a]),
      );
      expect(
        GridSort.pick(const GridSort('a', then: [_b]), 'b', true),
        const GridSort('b', then: [_a]),
      );
    });

    test('with Shift: a key in its place or the last one', () {
      expect(
        GridSort.picked(const GridSort('a'), 'b', false),
        const GridSort('a', then: [GridSortKey('b', ascending: false)]),
      );
      expect(
        GridSort.picked(const GridSort('a', then: [_b]), 'a', false),
        const GridSort('a', ascending: false, then: [_b]),
      );
    });
  });

  group('json', () {
    test('one key is stored as before', () {
      expect(const GridSort('total', ascending: false).toJson(), {
        'key': 'total',
        'asc': false,
      });
      expect(
        GridSort.fromJson({'key': 'total', 'asc': false}),
        const GridSort('total', ascending: false),
      );
    });

    test('the next keys go in «then» and come back', () {
      const sort = GridSort(
        'total',
        then: [GridSortKey('date', ascending: false)],
      );
      expect(sort.toJson(), {
        'key': 'total',
        'asc': true,
        'then': [
          {'key': 'date', 'asc': false},
        ],
      });
      expect(GridSort.fromJson(sort.toJson()), sort);
    });

    test('a broken value: the good keys stay, repeats are dropped', () {
      expect(
        GridSort.fromJson({
          'key': 'a',
          'then': [
            {'key': 'a'},
            'x',
            {'key': ''},
            {'key': 'b'},
          ],
        }),
        const GridSort('a', then: [_b]),
      );
      expect(GridSort.fromJson({'key': ''}), isNull);
      expect(GridSort.fromJson('a'), isNull);
    });
  });

  group('sortedOrderBy', () {
    // What counts as a tie on the first key, so that the second key applies:
    // numbers equal by value, dates on the same day, and texts that differ only
    // in case or apostrophe.
    test('numbers tie by value: 100 and 100.00 go by the second key', () {
      final sums = [
        for (final t in ['100.00', '-5', '100', '20.5']) Decimal.parse(t),
      ];
      final names = ['Б', 'В', 'А', 'Г'];
      expect(
        sortedOrderBy(4, [((i) => sums[i], true), ((i) => names[i], true)]),
        [1, 3, 2, 0],
      );
      expect(
        sortedOrderBy(4, [((i) => sums[i], false), ((i) => names[i], true)]),
        [2, 0, 3, 1],
      );
    });

    test('display dates order by the day, ties by the second key', () {
      final dates = sortValuesOfTexts([
        '05.11.2026',
        '30.10.2026',
        '05.11.2026',
        '',
      ]);
      final numbers = ['2', '1', '1', '3'];
      expect(
        sortedOrderBy(4, [((i) => dates[i], true), ((i) => numbers[i], true)]),
        [1, 2, 0, 3],
      );
      expect(
        sortedOrderBy(4, [((i) => dates[i], false), ((i) => numbers[i], true)]),
        [2, 0, 1, 3],
      );
    });

    test('texts tie up to case and the apostrophe; the alphabet is '
        'Ukrainian', () {
      final names = ["Комп'ютер", 'Ґудзик', 'КОМПʼЮТЕР', 'Гвинт', 'комп’ютер'];
      final codes = ['3', '9', '1', '8', '2'];
      expect(
        sortedOrderBy(5, [((i) => names[i], true), ((i) => codes[i], true)]),
        [3, 1, 2, 4, 0],
      );
      // A full tie keeps the order it had.
      expect(sortedOrderBy(5, [((i) => names[i], false)]), [0, 2, 4, 1, 3]);
      expect(compareUkFolded("м'ята", 'МЯТА'), 0);
      expect(compareUk("м'ята", 'МЯТА'), isNot(0)); // still a total order
    });
    test('surnames are in the order of the Ukrainian alphabet, as on the '
        'server', () {
      // The same list as in the server's `uk_sort_key` test.
      const sorted = [
        'Авраменко', 'Гнатюк', 'Ґалаґан', 'Дем’яненко', 'Ємець', //
        'Єременко', 'Жук', 'Зінченко', 'Іваненко', 'Їжакевич', 'Йосипенко',
        'Мареш', 'Марченко', "Мар'яненко", 'Марʼянчук', 'Яценко',
      ];
      expect(sorted.reversed.toList()..sort(compareUk), sorted);
      expect(compareUkFolded("Мар'яненко", 'МАР’ЯНЕНКО'), 0);
      expect(compareUkFolded('Мар`яненко', 'Мар´яненко'), 0);
    });
    test('ties of the first key are ordered by the second', () {
      final first = ['10', '20', '10', '10'];
      final second = ['Б', 'А', 'В', 'А'];
      expect(
        sortedOrderBy(4, [((i) => first[i], true), ((i) => second[i], true)]),
        [3, 0, 2, 1],
      );
      expect(
        sortedOrderBy(4, [((i) => first[i], true), ((i) => second[i], false)]),
        [2, 0, 3, 1],
      );
    });

    test('empty values last by each key; full ties keep their order', () {
      final first = ['1', '', '1', '1'];
      final second = ['', 'А', 'Б', 'Б'];
      expect(
        sortedOrderBy(4, [((i) => first[i], false), ((i) => second[i], true)]),
        [2, 3, 0, 1],
      );
    });
  });
}
