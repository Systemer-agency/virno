// Checks «Норми законодавства» (`NormsView`): a row per norm with its state on
// «На дату», the area filter, the search by name and code, the card page on
// Enter / F2 (it has its own tests in `norm_card_page/`), and «Нова версія» on
// Ins, disabled with the server's reason without the right.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/test_app.dart';
import '../../settings_fixtures.dart';
import 'norm_card_page/norm_card_page_harness.dart';
import 'norms_view_harness.dart';

void main() {
  group('Норми законодавства', () {
    testWidgets('a row per norm: the value on the business date, «діє з», '
        'the basis, «ваша версія»; a family of codes is not a row', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final view = app.harness(NormsViewHarness.kind);
      expect(rpc.lastParams('norms.list'), {'date': '2026-03-20'});
      expect(view.table.columns, [
        'Норма',
        'Ділянка',
        'Значення на 20.03.2026',
        'Діє з',
        'Підстава',
        'Ваша версія',
      ]);
      expect(view.table.rowCount, 4);
      final wage = view.row('Мінімальна заробітна плата (місячна)');
      expect(wage.cell('Значення на 20.03.2026').text, '9 000,00');
      expect(wage.cell('Діє з').text, '01.01.2026');
      expect(wage.cell('Підстава').text, 'Наказ про облікову політику');
      expect(
        wage.cell('Ваша версія').first(StatusBadgeHarness.kind).label,
        'ваша версія',
      );
      final regime = view.row('Режим строків реєстрації ПН');
      expect(regime.cell('Значення на 20.03.2026').text, 'не діє');
      expect(app.screen, hidesText('Середньорічний курс євро'));
      expect(app.screen, showsText('перелік: 3 рядки'));
    });

    testWidgets('the area and the search narrow the list; the apostrophe and '
        'the case do not matter', (tester) async {
      final app = await pumpApp(
        tester,
        settingsRpc(),
        location: AppRoutes.norms,
      );
      final view = app.harness(NormsViewHarness.kind);
      await view.area.choose('Податок на додану вартість');
      expect(view.table.columnTexts('Норма'), [
        'Ставки ПДВ, що діють',
        'Режим строків реєстрації ПН',
      ]);
      await view.area.choose('Усі ділянки');
      await view.search.search('ЄСВ');
      expect(view.table.columnTexts('Норма'), [
        'Максимальна база ЄСВ, кількість мінімальних зарплат',
      ]);
      await view.search.search('vat_rates');
      expect(view.table.columnTexts('Норма'), ['Ставки ПДВ, що діють']);
      await view.search.search('немає такої');
      expect(view.table.emptyText, 'Норм за «немає такої» немає');
      expect(app.screen, showsText('Норм за «немає такої» немає'));
    });

    testWidgets('«На дату» asks the states of that date', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final view = app.harness(NormsViewHarness.kind);
      await view.onDate.commitText('01.01.2027');
      expect(rpc.lastParams('norms.list'), {'date': '2027-01-01'});
      expect(view.table.columns[2], 'Значення на 01.01.2027');
      expect(app.screen, showsText('Значення на 01.01.2027'));
    });

    testWidgets('Enter opens the card of the norm on the date of the list; F2 '
        'the same; the buttons show their keys', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final view = app.harness(NormsViewHarness.kind);
      expect(view.list.actions.labels, ['Відкрити картку', 'Нова версія']);
      expect(view.list.action('open').tooltip, contains('(F2)'));
      expect(view.list.action('create').tooltip, contains('(Ins)'));
      final card = await view.openCard(
        'Максимальна база ЄСВ, кількість мінімальних зарплат',
      );
      expect(card.title, 'Максимальна база ЄСВ, кількість мінімальних зарплат');
      expect(
        app.location,
        AppRoutes.norm('esv_max_base_mult', date: '2026-03-20'),
      );
      expect(rpc.lastParams('norms.versions.list'), {
        'code': 'esv_max_base_mult',
        'asOf': '2026-03-20',
      });
      await card.keys.escape();
      expect(card, isNotShown);
      expect(app.location, AppRoutes.norms);
      await view.table.focus();
      await view.keys.edit();
      expect(app.screen.first(NormCardPageHarness.kind), isShown);
      expect(app.location, startsWith('/settings/norms/esv_max_base_mult'));
      expect(
        app.screen,
        showsText('Максимальна база ЄСВ, кількість мінімальних зарплат'),
      );
    });

    testWidgets('the address of an area filters the list', (tester) async {
      final app = await pumpApp(
        tester,
        settingsRpc(),
        location: '/settings?tab=norms&area=VAT',
      );
      final view = app.harness(NormsViewHarness.kind);
      expect(view.area.value, 'Податок на додану вартість');
      expect(view.table.rowCount, 2);
      expect(app.screen, hidesText('Ставка ЄСВ'));
    });

    testWidgets('without the right of the write «Нова версія» stays disabled '
        'with the reason of the server; Ins says it', (tester) async {
      final rpc = settingsRpc()
        ..on(
          'norms.list',
          (p) => normsList(p['date']! as String, reason: noSetupReason),
        );
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final view = app.harness(NormsViewHarness.kind);
      expect(view.newVersionButton.isEnabled, isFalse);
      expect(view.list.actions.reasonOf('create'), noSetupReason);
      await view.row('Ставки ПДВ, що діють').select();
      await view.keys.insertRow();
      expect(app.screen, showsText(noSetupReason));
      expect(rpc.count('norms.versions.set'), 0);
    });

    testWidgets('Ins writes a new version of the selected norm from the list', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final view = app.harness(NormsViewHarness.kind);
      final dialog = await view.newVersion(
        'Максимальна база ЄСВ, кількість мінімальних зарплат',
      );
      expect(
        dialog.title,
        'Нова версія: Максимальна база ЄСВ, кількість '
        'мінімальних зарплат',
      );
      await dialog.validFrom.commitText('01.01.2027');
      await dialog.value.commitText('20');
      await dialog.keys.submit();
      expect(rpc.paramsOf('norms.versions.set').map((p) => p['trial']), [
        true,
        null,
      ]);
      expect(rpc.lastParams('norms.versions.set'), {
        'code': 'esv_max_base_mult',
        'validFrom': '2027-01-01',
        'value': '20',
        'status': 'ENACTED',
      });
      expect(
        app.screen,
        showsText(
          'Версію «Максимальна база ЄСВ, кількість мінімальних зарплат» з '
          '01.01.2027 збережено',
        ),
      );
    });

    testWidgets('a change of the norms pushed by the server reloads the list', (
      tester,
    ) async {
      JsonMap push(String entity) => {
        'entity': entity,
        'id': 'x',
        'action': 'CHANGED',
      };
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final view = app.harness(NormsViewHarness.kind);
      final loads = rpc.count('norms.list');
      app.feed.push(push('CATALOG'));
      await view.settle();
      expect(rpc.count('norms.list'), loads);
      app.feed.push(push('NORMS'));
      await view.settle();
      expect(rpc.count('norms.list'), loads + 1);
    });
  });
}
