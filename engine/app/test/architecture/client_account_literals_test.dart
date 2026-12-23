// `client-account-literals`: the client names no account of the chart. The
// accounts of an operation, a default or a check come from the server
// (`item_accounts`, the metadata of the fields, `account.list`): an account
// written in Dart is a second home of an accounting rule, so when the server
// changes it, the client keeps the old one (`DEFAULT_STOCK_ACCOUNT = "281"`). A
// violation is a string literal in `lib/` that is a code of the chart
// (`engine/crates/engine/data/chart-291.yaml`: the accounts of Instruction
// № 291 and of the program) on a line about an account (account, рахун-, debit,
// credit, Дт, Кт, dr, cr, acc).
//
// Zero everywhere, with no list.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The codes of the chart of accounts.
Set<String> chartCodes(String yaml) => {
  for (final m in RegExp(r'''code:\s*["']?(\d{2,6})["']?''').allMatches(yaml))
    m[1]!,
};

final _about = RegExp(
  r'(account|рахун|debit|credit|(?<![\wА-Яа-яЇїІіЄєҐґ])(дт|кт|dr|cr|acc)(?![\wА-Яа-яЇїІіЄєҐґ]))',
  caseSensitive: false,
);

/// The account literals of [src] at [path].
List<Violation> accountLiterals(String path, String src, Set<String> chart) {
  final lines = src.split('\n');
  return [
    for (final l in stringLiterals(src))
      if (chart.contains(l.value) &&
          _about.hasMatch(lines[lineOf(src, l.start) - 1]))
        Violation(
          path,
          lineOf(src, l.start),
          "рахунок '${l.value}' у клієнті: рахунок дає сервер",
        ),
  ];
}

void main() {
  final chart = chartCodes(
    File('../crates/engine/data/chart-291.yaml').readAsStringSync(),
  );

  test('client-account-literals: the client names no account', () {
    final places = [
      for (final (path, src) in libSources())
        if (!path.endsWith('.g.dart')) ...accountLiterals(path, src, chart),
    ];
    expect(places, isEmpty, reason: places.join('\n'));
  });

  test('the scanner: an account on a line about an account', () {
    const chart = {'281', '631', '6411'};
    List<int> lines(String src) => [
      for (final v in accountLiterals('lib/x.dart', src, chart)) v.line,
    ];
    expect(lines("const defaultStockAccount = '281';"), [1]);
    expect(lines("x;\nfinal dr = '631';"), [2]);
    expect(lines("Text('Дт 6411')"), isEmpty); // a text, not the code alone
    expect(lines("final rows = ['281'];\nfinal kt = r['кт'];"), isEmpty);
    expect(lines("final year = '2026'; // account"), isEmpty);
    expect(lines("vatOf('19')"), isEmpty);
    expect(chartCodes('- {code: "01", name: x}\n- {code: "6411"}'), {
      '01',
      '6411',
    });
  });
}
