// Tests «Фінансові умови» of a contract card (`FinanceTerms`, the addition of
// `finance` to the card of the core catalog «Договори»): the panels beside the
// fields once the financial kind is chosen, F9 from any field, and the errors
// of a calculation under the fields of the card.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/finance/finance_module.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../finance_panel_test.dart'
    show financeBankId, financeContractId, financeRpc, financeSchedule;
import '../schedule_preview_dialog/schedule_preview_dialog_harness.dart';
import 'finance_terms_harness.dart';

void main() {
  testWidgets('an ordinary contract has no «Фінансові умови»', (tester) async {
    final rpc = financeRpc(finance: false);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/contract/$financeContractId',
    );
    expect(app.screen, showsText('Кредитний договір № 7', times: null));
    expect(app.financeTerms, isShown);
    expect(app.financeTerms.panels, isNotShown);
    expect(app.screen, hidesText('Фінансові умови'));
    expect(rpc.count('finance.contractState.get'), 0);
  });

  testWidgets('F9 calculates by the unsaved terms of the card', (tester) async {
    final rpc = financeRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/contract/$financeContractId',
    );
    await app.catalogItem.field('principal').enterText('120000');
    await app.screen.keys.copyRow(); // F9
    final params = rpc.lastParams('finance.schedule.calculate');
    expect(params.containsKey('contract'), isFalse);
    final terms = asJsonMap(params['terms']);
    expect(terms['finKind'], 'LOAN_RECEIVED');
    expect(terms['counterparty'], financeBankId);
    expect(double.parse(terms['principal'].toString()), 120000);
    // Representations of references are not terms.
    expect(terms.keys.where((k) => k.endsWith(r'$')), isEmpty);
    // A schedule of unsaved terms cannot be created yet.
    expect(app.screen.schedulePreview, isShown);
    expect(app.screen.schedulePreview.createButton, isNotShown);
  });

  testWidgets('errors of the terms are shown on the card fields', (
    tester,
  ) async {
    final rpc = financeRpc()
      ..onError(
        'finance.schedule.calculate',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Перевірте умови договору',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'terms.rate',
                'message': 'Ставка не може бути від\'ємною',
              },
            ],
          },
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/contract/$financeContractId',
    );
    final card = app.catalogItem;
    final finance = app.financeTerms.panels;
    await card.field('rate').enterText('-1');
    await finance.calcButton.tap();
    expect(app.screen.schedulePreview, isNotShown);
    // The banner and the message under «Процентна ставка».
    expect(app.screen, showsText('Перевірте умови договору'));
    expect(card.field('rate'), showsText('Ставка не може бути від\'ємною'));

    // A successful calculation clears them.
    rpc.onValue('finance.schedule.calculate', financeSchedule);
    await finance.calcButton.tap();
    expect(app.screen.schedulePreview, isShown);
    await app.screen.keys.escape();
    expect(app.screen, hidesText('Перевірте умови договору'));
    expect(app.screen, hidesText('Ставка не може бути від\'ємною'));
  });

  testWidgets('without the client module finance the card of a contract is '
      'its fields only', (tester) async {
    final rpc = financeRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/contract/$financeContractId',
      modules: [
        for (final m in clientModules)
          if (!identical(m, financeModule)) m,
      ],
    );
    expect(app.screen, showsText('Кредитний договір № 7', times: null));
    expect(app.financeTerms, isNotShown);
    expect(app.screen, hidesText('Фінансові умови'));
    expect(rpc.count('finance.contractState.get'), 0);
  });
}
