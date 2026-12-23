import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/help/help_find.dart';

// Tests the search on the open page of the help (Ctrl+F), which follows the
// same rule as every search of the client (`searchFold`).
void main() {
  test('the case and the way the apostrophe is written do not matter', () {
    const text = "Комп'ютерне програмування; КОМПʼЮТЕР і комп’ютер.";
    expect(findCount(text, 'компʼютер'), 3);
    expect(findCount(text, "КОМП'ЮТЕРНЕ"), 1);
    expect(findRanges(text, 'програм'), [(12, 19)]);
  });

  test('ranges in order, none overlapping; a blank query finds nothing', () {
    expect(findRanges('ааааа', 'аа'), [(0, 2), (2, 4)]);
    expect(findRanges('текст', '   '), isEmpty);
    expect(findRanges('', 'а'), isEmpty);
  });

  test('a run of spaces in the query matches spaces and line breaks', () {
    const text = 'податкова\nнакладна і податкова   накладна';
    expect(findRanges(text, 'податкова накладна'), [(0, 18), (21, 41)]);
  });

  test('the signs of a regular expression are letters of the query', () {
    expect(findCount('рах. 361 (дебет) і 3610', '(дебет)'), 1);
    expect(findCount('14.1.36 і 14x1x36', '14.1.36'), 1);
  });

  test('a letter whose lower case is longer keeps the ranges of the text', () {
    // «İ» (U+0130) is two code units in lower case, yet the ranges stay those
    // of the text as written.
    const text = 'İstanbul — Київ';
    expect(findRanges(text, 'київ'), [(11, 15)]);
  });
}
