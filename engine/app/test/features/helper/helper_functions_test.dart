// What the helper offers before the first question: what fits the page that is
// open, a refusal first, and nothing that needs the data without the consent.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/features/helper/helper_functions.dart';
import 'package:oblik/shell/screen_context.dart';

ScreenContext _screen({ScreenObject? object, String? error}) => ScreenContext(
  location: Uri.parse('/'),
  object: object,
  lastError: error == null
      ? null
      : ScreenCallError(method: 'doc.post', message: error, at: DateTime.now()),
);

ScreenObject _document(String status) => ScreenObject(
  kind: ScreenObjectKind.document,
  type: 'trade.sales_invoice',
  id: 'x',
  body: {'status': status},
);

List<HelperFunction> _of(ScreenContext screen, {bool data = true}) =>
    helperFunctions(screen, data: data, period: Period(2026, 3));

List<String> _ids(ScreenContext screen, {bool data = true}) => [
  for (final f in _of(screen, data: data)) f.id,
];

void main() {
  test(
    'with nothing open: the month, the debts, the taxes and the documents',
    () {
      expect(_ids(_screen()), [
        'month',
        'debtors',
        'taxes',
        'closing',
        'draft',
        'find',
      ]);
      final month = _of(_screen()).first;
      expect(month.text, contains('березень 2026 року'));
      expect(month.begins, isFalse);
    },
  );

  test('a refusal comes first', () {
    expect(_ids(_screen(error: 'Місяць закрито')).first, 'error');
    expect(
      _of(_screen(error: 'Місяць закрито')).first.text,
      contains('«Місяць закрито»'),
    );
  });

  test('a document: filled in until it is posted, then explained', () {
    expect(_ids(_screen(object: _document('DRAFT'))), [
      'fill',
      'check',
      'how',
      'post',
    ]);
    expect(_ids(_screen(object: _document('POSTED'))), [
      'entries',
      'next',
      'fix',
    ]);
  });

  test('a counterparty: the settlements and a letter; a report: what it '
      'says', () {
    const party = ScreenObject(
      kind: ScreenObjectKind.catalogItem,
      type: 'counterparty',
      id: 'x',
    );
    expect(_ids(_screen(object: party)).take(2), ['settlements', 'reminder']);
    const other = ScreenObject(
      kind: ScreenObjectKind.catalogItem,
      type: 'item',
      id: 'x',
    );
    expect(_ids(_screen(object: other)), ['how', 'use']);
    const report = ScreenObject(
      kind: ScreenObjectKind.report,
      type: 'trial_balance',
    );
    expect(_ids(_screen(object: report)).first, 'conclusion');
  });

  test('without the consent only questions about the program', () {
    for (final screen in [
      _screen(),
      _screen(object: _document('DRAFT')),
      _screen(object: _document('POSTED')),
    ]) {
      final offered = _of(screen, data: false);
      expect(offered, isNotEmpty);
      for (final f in offered) {
        expect(f.text, f.label);
        expect(f.text, endsWith('?'));
      }
    }
  });

  test('the names on one screen are different', () {
    for (final screen in [
      _screen(error: 'Відмова'),
      _screen(object: _document('DRAFT')),
      _screen(object: _document('POSTED')),
    ]) {
      final ids = _ids(screen);
      expect(ids.toSet(), hasLength(ids.length));
    }
  });
}
