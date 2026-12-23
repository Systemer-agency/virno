// «Внутрішній №», the number the program assigns, is read-only and narrow in
// the form; a new document shows «Присвоїть програма» in it. «⋮ → Змінити
// номер» gives a saved document another number after a dialog that states the
// old one and the rule of uniqueness; the server's rejection (the number is
// taken) stays under the field. On a form that may not be changed, the entry is
// off with the reason.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _taken =
    'Внутрішній № «РН-000011» уже має інший документ цього виду за 2026 рік '
    '(від 14.03.2026). Вкажіть інший номер';

/// The invoice as the server returns it, with «Внутрішній №» read-only.
JsonMap _invoice({String status = 'POSTED', String number = 'РН-000012'}) => {
  ...invoiceJson(status: status),
  'number': number,
  'fieldStates': {
    'number': {'readOnly': true},
  },
};

FakeRpc _rpc() {
  final rpc = standardRpc()..onValue('doc.get', _invoice());
  rpc.on('doc.number.set', (p) {
    if (p['number'] == 'РН-000011') {
      throw RpcException(
        code: RpcErrorCode.validation,
        message: 'Номер не змінено',
        data: {
          'kind': 'VALIDATION',
          'messages': [
            {'code': 'BUSINESS_RULE', 'pointer': '/number', 'message': _taken},
          ],
        },
      );
    }
    return {..._invoice(number: p['number']! as String), 'version': 4};
  });
  return rpc;
}

void main() {
  testWidgets('«Внутрішній №» of a saved document is read-only; «⋮ → Змінити '
      'номер» asks for the new one and the form shows it', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    expect(form.number.label, 'Внутрішній №');
    expect(form.number.isReadOnly, isTrue);
    expect(form.number.text, 'РН-000012');

    final menu = await form.openMore();
    final entry = menu.item(const Key('doc-number-set'));
    expect(entry.label, 'Змінити номер');
    expect(entry.isEnabled, isTrue);
    await menu.choose(const Key('doc-number-set'));
    final dialog = app.screen.first(FormDialogHarness.kind);
    expect(dialog.title, 'Змінити внутрішній №');
    expect(dialog, showsTextContaining('Зараз: РН-000012 від 15.03.2026.'));
    expect(dialog, showsTextContaining('за 2026 рік'));
    expect(dialog, showsTextContaining('Документ буде перепроведено.'));
    expect(dialog, showsTextContaining('журнал змін'));
    expect(dialog.field('number').text, 'РН-000012');

    // A number another invoice has: the refusal under the field.
    await dialog.field('number').enterText('РН-000011');
    await dialog.ctrl(LogicalKeyboardKey.enter);
    expect(app.screen.has(FormDialogHarness.kind), isTrue);
    expect(dialog, showsText(_taken));

    await dialog.field('number').enterText('РН-000007');
    await dialog.ctrl(LogicalKeyboardKey.enter);
    expect(rpc.lastParams('doc.number.set'), {
      'id': invoiceId,
      'number': 'РН-000007',
      'expectedVersion': 3,
    });
    expect(app.screen.has(FormDialogHarness.kind), isFalse);
    expect(form.number.text, 'РН-000007');
    expect(form.subtitle, 'РН-000007 від 15.03.2026');
    expect(
      app.screen.snack.message,
      'Внутрішній № змінено: РН-000012 → РН-000007',
    );
  });

  testWidgets('a new document: «Внутрішній №» says «Присвоїть програма», '
      '«Змінити номер» is off with the reason', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc()..onValue('doc.new', {
        ...invoiceJson(id: null),
        'fieldStates': {
          'number': {'readOnly': true},
        },
      }),
      location: '/documents/new/trade.sales_invoice',
    );
    final form = app.documentForm;
    expect(form.number.hintText, 'Присвоїть програма');
    expect(form.number.isReadOnly, isTrue);
    final menu = await form.openMore();
    final entry = menu.item(const Key('doc-number-set'));
    expect(entry.isEnabled, isFalse);
    expect(
      entry.hasTooltip('Внутрішній № присвоїть програма під час запису'),
      isTrue,
    );
  });

  testWidgets('a form that may not be changed: the entry is off with the '
      'reason of the server', (tester) async {
    const noEdit =
        'Немає права «Зміна» для документів «Реалізація товарів '
        'і послуг»';
    final app = await pumpApp(
      tester,
      standardRpc()..onValue('doc.get', {
        ..._invoice(),
        'fieldStates': {
          '': {'readOnly': true, 'hint': noEdit, 'cause': 'ACCESS'},
          'number': {'readOnly': true},
        },
        'availableActions': [
          {'id': 'edit', 'enabled': false, 'reason': noEdit},
        ],
      }),
      location: '/documents/$invoiceId',
    );
    final menu = await app.documentForm.openMore();
    final entry = menu.item(const Key('doc-number-set'));
    expect(entry.isEnabled, isFalse);
    expect(entry.hasTooltip(noEdit), isTrue);
  });

  // A number typed immediately after «⋮ → Змінити номер» must not be lost: the
  // command opens its dialog after the menu closes, and the field takes the
  // keyboard after its first frame.
  for (final web in [true, false]) {
    testWidgets('${web ? 'the web' : 'the desktop'}: «⋮ → Змінити номер» '
        'and the number typed at once — it replaces the old one whole', (
      tester,
    ) async {
      refKeepsTypedKeys = web;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => !web;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      debugDefaultTargetPlatformOverride = TargetPlatform.linux;
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
      );
      final form = app.documentForm;
      final menu = await form.openMore();
      await menu.item(const Key('doc-number-set')).clickWithoutSettle();
      await form.keys.typeAsTheBrowserAtOnce('РН-000007');
      final dialog = app.screen.first(FormDialogHarness.kind);
      expect(dialog.field('number').text, 'РН-000007');
      debugDefaultTargetPlatformOverride = null;
    });
  }
}
