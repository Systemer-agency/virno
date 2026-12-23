// Tests the catalog list through its library harness.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets('catalog list: rows, search, an element opened', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    final list = app.catalogList;
    expect(list.table.columnTexts('Назва'), contains('ТОВ «Альфа»'));
    expect(list.table, hidesText('ТОВ «Бета»'));
    expect(list.createButton, isShown);
    await list.search('альфа');
    expect(rpc.lastParams('catalog.list')['search'], 'альфа');
    rpc.on(
      'catalog.get',
      (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
    );
    await list.open('ТОВ «Альфа»');
    expect(app.location, '/catalogs/counterparty/$alphaId');
    final card = app.catalogItem;
    expect(card.name.text, 'ТОВ «Альфа»');
    // «Записати і закрити ▾» with «Записати» in its menu
    expect(card.saveSplit.label, 'Записати і закрити');
    expect(card.saveSplit.tooltip, 'Записати і закрити (Ctrl+Enter)');
    final save = await card.saveEntry();
    expect(save.label, 'Записати Ctrl+S');
  });
}
