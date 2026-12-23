// `searchFold`: one rule for the client's searches, in which neither the case
// nor the way the apostrophe is written matters.
//
// The client and the server fold text the same way:
// `engine/crates/kernel/data/search-fold.json` holds the shared examples, and
// the Rust test
// `kernel::search::tests::shared_examples_of_the_client_and_the_server` reads
// the same file. The server is the reference: a difference is fixed in the
// client.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/search_text.dart';
import 'package:oblik/core/json.dart';

/// `engine/crates/kernel/data/search-fold.json` of the repository (the tests run in `engine/app/`).
JsonMap _fixture() => asJsonMap(
  jsonDecode(File('../crates/kernel/data/search-fold.json').readAsStringSync()),
  'search-fold.json',
);

List<JsonMap> _cases(JsonMap fixture, String key) => [
  for (final c in fixture[key] as List<Object?>) asJsonMap(c, key),
];

void main() {
  test('the three apostrophes find the same, the case does not matter', () {
    const kved = "62.01 Комп'ютерне програмування";
    for (final typed in [
      'Компʼютерне',
      'Комп’ютерне',
      "Комп'ютерне",
      'КОМПʼЮТЕРНЕ',
    ]) {
      expect(searchContains(kved, typed), isTrue, reason: typed);
      expect(searchStartsWith("Комп'ютерне", typed), isTrue, reason: typed);
    }
    expect(searchFold('Компʼютерне'), searchFold('Комп’ютерне'));
    expect(searchFold('Компʼютерне'), "комп'ютерне");
  });

  test('a blank query is in every text; a letter is not an apostrophe', () {
    const kved = "62.01 Комп'ютерне програмування";
    expect(searchContains(kved, '  '), isTrue);
    expect(searchContains(kved, 'Компютерне'), isFalse);
    expect(searchContains(kved, 'Компьютерне'), isFalse);
  });

  group('the shared examples of the client and the server '
      '(engine/crates/kernel/data/search-fold.json)', () {
    final fixture = _fixture();

    test('the same apostrophes', () {
      final shared = [
        for (final a in fixture['apostrophes'] as List<Object?>) a as String,
      ];
      expect(shared, isNotEmpty);
      for (final a in shared) {
        expect(a.runes.length, 1, reason: 'one character: «$a»');
        expect(searchFold(a), "'", reason: 'U+${_hex(a)} folds to «\'»');
      }
      // Every character the client treats as an apostrophe is in the file: the
      // client folds no more than the server.
      for (var c = 0x20; c <= 0x2fff; c++) {
        final ch = String.fromCharCode(c);
        if (apostrophes.hasMatch(ch)) {
          expect(shared, contains(ch), reason: 'U+${_hex(ch)}');
        }
      }
    });

    test('fold', () {
      final cases = _cases(fixture, 'fold');
      expect(cases, isNotEmpty);
      for (final c in cases) {
        final text = c['text'] as String;
        expect(searchFold(text), c['folded'], reason: '«$text»');
      }
    });

    test('contains', () {
      final cases = _cases(fixture, 'contains');
      expect(cases, isNotEmpty);
      for (final c in cases) {
        final (text, query) = (c['text'] as String, c['query'] as String);
        expect(
          searchContains(text, query),
          c['found'],
          reason: '«$query» in «$text»',
        );
      }
    });

    test('startsWith', () {
      final cases = _cases(fixture, 'startsWith');
      expect(cases, isNotEmpty);
      for (final c in cases) {
        final (text, query) = (c['text'] as String, c['query'] as String);
        expect(
          searchStartsWith(text, query),
          c['found'],
          reason: '«$text» starts with «$query»',
        );
      }
    });
  });
  group('searchMatch: the ranks', () {
    SearchRank? rank(String name, String query) =>
        searchMatch(name, query)?.rank;

    test('from the exact name to the letters in their order', () {
      expect(rank('Облікова політика', 'облікова політика'), SearchRank.exact);
      expect(
        rank('Облікова політика', 'ОБЛІКОВА   ПОЛІТИКА '),
        SearchRank.exact,
      );
      expect(rank('Облікова політика', 'облік'), SearchRank.prefix);
      expect(rank('Звіт служби доставки', 'звіт дос'), SearchRank.words);
      expect(rank('Звіт служби доставки', 'служби'), SearchRank.words);
      expect(rank('Звіт служби доставки', 'звітдос'), SearchRank.wordStarts);
      expect(rank('Звіт служби доставки', 'зсд'), SearchRank.wordStarts);
      expect(rank('Оборотно-сальдова відомість', 'осв'), SearchRank.wordStarts);
      expect(rank('Склад', 'склд'), SearchRank.letters);
      expect(rank('Авансовий звіт', 'авнсзв'), SearchRank.letters);
    });

    test('the words of the name keep their order', () {
      expect(rank('Звіт служби доставки', 'достзвіт'), isNull);
      expect(rank('Звіт служби доставки', 'дз'), isNull);
    });

    test('the letters start at the start of a word and need three', () {
      // «лд» in «Склад» is two letters, too few for a loose search.
      expect(rank('Склад', 'лд'), isNull);
      // «клд» is in «Склад» but starts in the middle of the word.
      expect(rank('Склад', 'клд'), isNull);
    });

    // A word the accountant typed that is a whole word of the other texts (a
    // keyword, another name in full) ranks above the loose matches of the name,
    // which are letters that merely come in order (otherwise «премія» finds
    // «Переміщення товарів» instead of «Заохочення» with the keyword «премія»).
    // A part of a word of those texts is still the weakest match.
    test('a word of the other texts is above a loose match of the name', () {
      expect(
        searchMatch(
          'Помічник налаштування',
          'політика',
          also: ['Облікова політика організації'],
        )?.rank,
        SearchRank.keywords,
      );
      expect(
        searchMatch('Заохочення', 'премія', also: ['премія бонус'])?.rank,
        SearchRank.keywords,
      );
      expect(
        searchMatch('Переміщення товарів', 'премія')?.rank,
        SearchRank.letters,
      );
      expect(
        searchMatch('Заохочення', 'премії', also: ['премія'])?.rank,
        SearchRank.keywords,
        reason: 'another form of the keyword',
      );
      expect(
        searchMatch('Каса', 'літик', also: ['Облікова політика'])?.rank,
        SearchRank.other,
      );
      expect(
        searchMatch('Помічник налаштування', 'політика', also: const []),
        isNull,
      );
    });

    test('no loose rank is above a word match, whatever the texts', () {
      const loose = [SearchRank.wordStarts, SearchRank.letters];
      for (final (name, query, also) in [
        ('Переміщення товарів', 'премія', ['премія']),
        ('Помічник налаштування', 'політика', ['політика']),
        ('Звіт служби доставки', 'доставка', ['доставка']),
        ('Поліпшення необоротних активів', 'пн', ['пн']),
      ]) {
        final m = searchMatch(name, query, also: also)!;
        expect(loose, isNot(contains(m.rank)), reason: '«$query» — «$name»');
      }
    });

    test('another form of a word of the name is a word of it', () {
      expect(rank('Податковий статус', 'податкові статуси'), SearchRank.words);
      expect(rank('Податкові статуси', 'податковий статус'), SearchRank.words);
      expect(searchMatch('Податковий статус', 'податкові статуси')?.ranges, [
        (0, 10),
        (11, 17),
      ]);
      // A longer word is not a form of a short one.
      expect(rank('Звіт служби доставки', 'звітдос'), SearchRank.wordStarts);
      expect(searchSameWord('премії', 'премія'), isTrue);
      expect(searchSameWord('собівартість', 'собівартості'), isTrue);
      expect(
        rank('Встановлення планової собівартості', 'планова собівартість'),
        SearchRank.words,
      );
      expect(searchSameWord('звітдос', 'звіт'), isFalse);
      expect(searchSameWord('звітдос', 'звіти'), isFalse);
      expect(searchSameWord('пре', 'премія'), isTrue);
      expect(searchSameWord('па', 'пароль'), isFalse);
    });

    test('a blank query is in every name', () {
      expect(
        searchMatch('Каса', '  '),
        const SearchMatch(SearchRank.words, []),
      );
    });

    test('without fuzzy only the parts of words are found', () {
      expect(
        searchMatch('Звіт служби доставки', 'звітдос', fuzzy: false),
        isNull,
      );
      expect(
        searchMatch('Звіт служби доставки', 'дост', fuzzy: false)?.rank,
        SearchRank.words,
      );
    });

    test('the spread: fewer unused words, fewer letters between', () {
      final pn = searchMatch('Податкова накладна', 'пн')!;
      final pna = searchMatch('Поліпшення необоротних активів', 'пн')!;
      expect(pn.rank, SearchRank.wordStarts);
      expect(pna.rank, SearchRank.wordStarts);
      expect(pn.compareTo(pna), lessThan(0));
      expect(pn.spread, 0);
      expect(pna.spread, 1);
    });
  });

  group('searchMatch: the ranges to highlight', () {
    List<String> parts(String name, String query) => [
      for (final (a, b) in searchMatch(name, query)!.ranges)
        name.substring(a, b),
    ];

    test('in the name as it is written', () {
      expect(parts('Облікова політика', 'ОБЛІК'), ['Облік']);
      expect(parts('Облікова політика', 'облікова політика'), [
        'Облікова політика',
      ]);
      expect(parts('Звіт служби доставки', 'дос звіт'), ['Звіт', 'дос']);
      expect(parts('Звіт служби доставки', 'звітдос'), ['Звіт', 'дос']);
      expect(parts('Оборотно-сальдова відомість', 'осв'), ['О', 'с', 'в']);
      expect(parts('Склад', 'склд'), ['Скл', 'д']);
      expect(parts("Комп'ютерне програмування", 'компʼют'), ["Комп'ют"]);
    });

    test('a word is found at the start of a word first', () {
      // «ка» is inside «Податкова» too; the start of «касовий» is shown.
      expect(parts('Податкова касова книга', 'кас'), ['кас']);
      expect(searchMatch('Податкова касова книга', 'кас')!.ranges, [(10, 13)]);
    });

    test('the parts that touch are one range', () {
      expect(searchMatch('Каса', 'каса')!.ranges, [(0, 4)]);
      expect(searchMatch('Звіт служби доставки', 'звіт зві')!.ranges, [(0, 4)]);
    });

    test('a character whose lower case is longer keeps the ranges', () {
      // «İ» (U+0130) lowers to two code units, «i̇».
      const name = 'İz Каса';
      expect(parts(name, 'каса'), ['Каса']);
    });
  });

  group('the first result: a loose match never pushes an exact one down', () {
    // The names a search of the client lists (Ctrl+K, the lists of reports
    // and catalogs), with the other texts it searches by.
    const items = <(String, List<String>, List<String>)>[
      ('Помічник налаштування', [], ['облікова політика організації']),
      ('Облікова політика', [], []),
      ('Облікові регістри', [], []),
      ('Звіт служби доставки', [], []),
      ('Звіт про рух грошових коштів', [], []),
      ('Поліпшення необоротних активів', ['ПНА'], []),
      ('Податкова накладна', ['ПН'], []),
      ('Розрахунок коригування', ['РК'], []),
      ('Прибутковий касовий ордер', ['ПКО'], []),
      ('Видатковий касовий ордер', ['ВКО'], []),
      ('Касова книга', [], []),
      ('Каса', [], []),
      ('Банк', [], []),
      ('Банківські рахунки', [], []),
      ('Оборотно-сальдова відомість', ['ОСВ'], []),
      ('Аналіз рахунку', [], []),
      ('Картка рахунку', [], []),
      ('Авансовий звіт', [], []),
      ('Склад', [], []),
      ('Складські залишки', [], []),
      ('Номенклатура', [], []),
      ('Номенклатурні групи', [], []),
      ('Контрагенти', [], []),
      ('Договори контрагентів', [], []),
      ('Прийняття на роботу', [], ['прийом']),
      ('Нарахування зарплати', ['ЗП'], []),
    ];
    String first(String query) => searchRanked(
      items,
      query,
      (i) => i.$1,
      aliasesOf: (i) => i.$2,
      alsoOf: (i) => i.$3,
    ).first.$1;

    const pairs = <String, String>{
      // The name, not the wizard that mentions it.
      'облікова політика': 'Облікова політика',
      'облікова': 'Облікова політика',
      'облік': 'Облікова політика',
      'облікові': 'Облікові регістри',
      'звіт дос': 'Звіт служби доставки',
      'звітдос': 'Звіт служби доставки',
      'звіт': 'Звіт служби доставки',
      'звітрух': 'Звіт про рух грошових коштів',
      // The abbreviation finds this name, not «Помічник налаштування», whose
      // words also start with «п» and «н».
      'пн': 'Податкова накладна',
      'пна': 'Поліпшення необоротних активів',
      'пко': 'Прибутковий касовий ордер',
      'прибкас': 'Прибутковий касовий ордер',
      'вко': 'Видатковий касовий ордер',
      'каса': 'Каса',
      'касов': 'Касова книга',
      'банк': 'Банк',
      'банкрах': 'Банківські рахунки',
      'осв': 'Оборотно-сальдова відомість',
      'склад': 'Склад',
      'склзал': 'Складські залишки',
      'склд': 'Склад',
      'номгруп': 'Номенклатурні групи',
      'номенклатура': 'Номенклатура',
      'договконтр': 'Договори контрагентів',
      'контрагенти': 'Контрагенти',
      'авнсзв': 'Авансовий звіт',
      'аналрах': 'Аналіз рахунку',
      'прийом': 'Прийняття на роботу',
    };

    for (final MapEntry(key: query, value: expected) in pairs.entries) {
      test('«$query» → «$expected»', () => expect(first(query), expected));
    }

    test('nothing that does not answer is listed', () {
      expect(searchRanked(items, 'ххх', (i) => i.$1), isEmpty);
    });

    test('a blank query keeps the order', () {
      expect(
        searchRanked(items, '', (i) => i.$1).map((i) => i.$1),
        items.map((i) => i.$1),
      );
    });

    test('equal matches keep their order', () {
      expect(
        searchRanked(['Касова книга', 'Касовий звіт', 'Каса'], 'кас', (s) => s),
        ['Касова книга', 'Касовий звіт', 'Каса'],
      );
    });
  });
}

String _hex(String ch) =>
    ch.runes.single.toRadixString(16).toUpperCase().padLeft(4, '0');
