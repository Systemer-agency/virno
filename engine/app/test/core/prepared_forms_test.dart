// The initial bodies of new forms: held in the client's memory under a one-time
// key and taken once; whoever put a body hears what became of its form, in
// order.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/prepared_forms.dart';

void main() {
  test('a body is taken once, by a form of its kind, as it was put', () {
    final forms = PreparedForms();
    final body = {
      'header': {'counterparty': 'a'},
    };
    final key = forms.put(
      PreparedFormKind.document,
      'trade.sales_invoice',
      body,
    );
    // The body was copied, so a change to the caller's map changes nothing.
    (body['header']! as Map)['counterparty'] = 'b';
    expect(forms.claim(key, PreparedFormKind.catalogItem), isNull);
    final session = forms.claim(key, PreparedFormKind.document)!;
    expect(session.type, 'trade.sales_invoice');
    expect(session.body, {
      'header': {'counterparty': 'a'},
    });
    expect(forms.claim(key, PreparedFormKind.document), isNull);
    expect(forms.claim('no-such-key', PreparedFormKind.document), isNull);
  });

  test('keys are new each time and say nothing of the body', () {
    final forms = PreparedForms();
    final keys = {
      for (var i = 0; i < 50; i++)
        forms.put(PreparedFormKind.document, 'x', const {}),
    };
    expect(keys, hasLength(50));
    for (final k in keys) {
      expect(k, matches(RegExp(r'^[a-z2-9]{12}$')));
    }
  });

  test('the outcomes come in order: opened once, saves, closed once', () {
    final heard = <PreparedFormOutcome>[];
    final forms = PreparedForms();
    final key = forms.put(
      PreparedFormKind.document,
      'x',
      const {},
      onOutcome: heard.add,
    );
    final s = forms.claim(key, PreparedFormKind.document)!;
    s
      ..report(const PreparedFormOpened(body: {}))
      ..report(const PreparedFormRefused('again'))
      ..report(const PreparedFormSaved(body: {}, id: '1'))
      ..report(const PreparedFormSaved(body: {}, id: '1', posted: true));
    expect(s.saved, isTrue);
    s
      ..close()
      ..close()
      ..report(const PreparedFormSaved(body: {}, id: '1'));
    expect(heard, [
      isA<PreparedFormOpened>(),
      isA<PreparedFormSaved>(),
      isA<PreparedFormSaved>(),
      isA<PreparedFormClosed>(),
    ]);
    expect((heard.last as PreparedFormClosed).saved, isTrue);
  });

  test('a listener that throws does not stop the form', () {
    final forms = PreparedForms();
    final key = forms.put(
      PreparedFormKind.catalogItem,
      'x',
      const {},
      onOutcome: (_) => throw StateError('the caller broke'),
    );
    final s = forms.claim(key, PreparedFormKind.catalogItem)!;
    s.report(const PreparedFormOpened(body: {}));
    s.close();
    expect(s.closed, isTrue);
  });

  test('a key nobody will claim is dropped with the reason', () {
    final heard = <PreparedFormOutcome>[];
    final forms = PreparedForms();
    final key = forms.put(
      PreparedFormKind.document,
      'x',
      const {},
      onOutcome: heard.add,
    );
    forms.drop(key, 'не відкрилось');
    expect((heard.single as PreparedFormRefused).reason, 'не відкрилось');
    expect(forms.claim(key, PreparedFormKind.document), isNull);
  });
}
