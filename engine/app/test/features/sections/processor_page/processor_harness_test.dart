// Tests a section processor through its library harness.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// A section with a module processor that changes data
/// (`production.calculate`).
FakeRpc _processorRpc() => standardRpc()
  ..onValue('meta.sections', [
    {
      'code': 'production',
      'label': 'Виробництво',
      'icon': 'factory',
      'order': 50,
      'help': 'production',
      'groups': [
        {
          'code': 'processors',
          'label': 'Обробки',
          'items': [
            {
              'kind': 'PROCESSOR',
              'code': 'production.costing',
              'label': 'Калькуляція собівартості',
              'method': 'production.calculate',
              'module': 'production',
            },
          ],
        },
      ],
    },
  ])
  // `api.method`: a Method Object with a Content
  // Descriptor per param and its LIVR rules in `x-livr`.
  ..onValue('api.method', {
    'apiHash': 'h',
    'method': {
      'name': 'production.calculate',
      'summary': 'Калькуляція собівартості',
      'paramStructure': 'by-name',
      'params': [
        {
          'name': 'org',
          'summary': 'Організація',
          'required': true,
          'x-livr': ['required', 'uuid'],
        },
        {
          'name': 'period',
          'summary': 'Місяць',
          'required': true,
          'x-livr': ['required', 'period'],
        },
        {
          'name': 'note',
          'required': false,
          'x-livr': ['trim', 'string'],
        },
      ],
      'x-kind': 'COMMAND',
      'x-effect': 'LEDGER',
    },
  })
  ..onValue('production.calculate', {'message': 'Розраховано 2 продукти'});

void main() {
  testWidgets('processor: parameters by kind, Ctrl+Enter, confirmation, '
      'result', (tester) async {
    final rpc = _processorRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/processor/production/production.costing',
    );
    final processor = app.processor;
    expect(processor.title, 'Калькуляція собівартості');
    expect(processor.param(FieldHarness.kind, 'period').text, '03.2026');
    await processor.param(TextFieldHarness.kind, 'note').enterText('ок');
    expect(processor.runButton.label, 'Виконати');
    expect(processor.runButton.tooltip, contains('(Ctrl+Enter)'));
    await processor.run();
    final ask = processor.confirmDialog;
    expect(ask, isShown);
    await ask.confirm();
    expect(rpc.lastParams('production.calculate'), {
      'org': orgId,
      'period': '2026-03',
      'note': 'ок',
    });
    expect(processor.result, showsText('message: Розраховано 2 продукти'));
  });
}
