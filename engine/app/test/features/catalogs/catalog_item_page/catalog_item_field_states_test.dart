// Tests that the card of a catalog item takes the state of its fields from the
// server (`fieldStates` of `catalog.get`): the tax status of an organization
// that the «Податковий статус» documents give for today is read-only and says
// why; the card shows the values the server computed.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _hint = 'Змінюється документом «Податковий статус»';

FakeRpc _rpc({required JsonMap fieldStates}) => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on(
    'catalog.get',
    (p) => {
      ...organizations.firstWhere((o) => o['id'] == p['id']),
      'fieldStates': fieldStates,
    },
  );

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('organization'),
  );
  unawaited(app.router.push(AppRoutes.catalogItem('organization', orgId)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

void main() {
  testWidgets('a field the server computes is read-only and says why', (
    tester,
  ) async {
    final app = await _open(
      tester,
      _rpc(
        fieldStates: {
          'vatPayer': {'readOnly': true, 'hint': _hint},
        },
      ),
    );
    final vat = app.catalogItem.field('vatPayer');
    expect(
      (vat.isChecked, vat.isReadOnly, vat.checkbox.isEnabled, vat.helperText),
      (true, true, false, _hint),
    );
    // The other fields stay editable.
    expect(app.catalogItem.field('edrpou').isEnabled, isTrue);
  });

  // A derived field the accountant changed by hand stays editable;
  // the server says why it no longer follows its source (`hint`).
  testWidgets('«Змінено вручну» of the server under an editable field', (
    tester,
  ) async {
    const manual =
        'Змінено вручну. Очистіть поле, щоб програма знову заповнила '
        'його сама';
    final app = await _open(
      tester,
      _rpc(
        fieldStates: {
          'vatPayer': {'hint': manual},
        },
      ),
    );
    final vat = app.catalogItem.field('vatPayer');
    expect(
      (vat.isReadOnly, vat.checkbox.isEnabled, vat.helperText),
      (false, true, manual),
    );
    expect(app.catalogItem.field('edrpou').helperText, isNull);
  });

  testWidgets('without a state of the server the field is editable', (
    tester,
  ) async {
    final app = await _open(tester, _rpc(fieldStates: const {}));
    final vat = app.catalogItem.field('vatPayer');
    expect(
      (vat.isReadOnly, vat.checkbox.isEnabled, vat.helperText),
      (false, true, null),
    );
  });

  testWidgets('a field the server hides is not shown on the card', (
    tester,
  ) async {
    final app = await _open(
      tester,
      _rpc(
        fieldStates: {
          'vatPayer': {'visible': false},
        },
      ),
    );
    expect(app.catalogItem.field('vatPayer').exists, isFalse);
    expect(app.catalogItem.field('edrpou').exists, isTrue);
  });

  testWidgets('a field the server requires is marked as required', (
    tester,
  ) async {
    final app = await _open(
      tester,
      _rpc(
        fieldStates: {
          'vatPayer': {'required': true},
        },
      ),
    );
    final vat = app.catalogItem.field('vatPayer');
    expect((vat.label, vat.isRequired), ('Платник ПДВ *', true));
    // The metadata of the other fields is unchanged.
    expect(app.catalogItem.field('edrpou').label, 'ЄДРПОУ *');
  });
}
