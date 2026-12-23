// Proof, point 3: the field states of one act come from the server
// (`fieldStates` of `doc.get`), and the form of a type unknown to the client
// follows them: hidden, required, locked with its reason, the options of a list
// narrowed.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/test_app.dart';
import 'proof_fixtures.dart';

Future<DocumentFormHarness> _open(
  WidgetTester tester,
  JsonMap fieldStates,
) async {
  final app = await pumpApp(
    tester,
    proofRpc(act: tastingAct(fieldStates: fieldStates)),
    location: AppRoutes.document(actId),
  );
  return app.documentForm;
}

void main() {
  testWidgets('visible: false — the field is not on the form', (tester) async {
    final form = await _open(tester, {
      'impression': {'visible': false},
    });
    expect(form.field('impression').exists, isFalse);
    expect(
      form.first(FormBuilderHarness.kind).fieldNames,
      isNot(contains('impression')),
    );
    expect(form.field('taster').exists, isTrue);
  });

  testWidgets('required: true — the field is marked as required', (
    tester,
  ) async {
    final plain = await _open(tester, {});
    expect(plain.field('taster').label, 'Дегустатор');

    final form = await _open(tester, {
      'taster': {'required': true},
    });
    final taster = form.field('taster');
    expect((taster.label, taster.isRequired), ('Дегустатор *', true));
  });

  testWidgets('readOnly with a hint — the field is locked, the reason under '
      'it', (tester) async {
    const reason = 'Ціну зафіксовано договором поставки';
    final form = await _open(tester, {
      'bottlePrice': {'readOnly': true, 'hint': reason},
    });
    final price = form.field('bottlePrice');
    expect((price.isReadOnly, price.helperText), (true, reason));
    expect(price.text, '320,5000');
    // The other fields stay editable.
    expect(form.field('fee').isReadOnly, isFalse);
  });

  testWidgets('options — the list offers only what the server allows', (
    tester,
  ) async {
    final form = await _open(tester, {
      'verdict': {
        'options': ['EXCELLENT', 'GOOD'],
      },
    });
    expect(form.field('verdict').dropdown.options, ['—', 'Відмінно', 'Добре']);
  });
}
