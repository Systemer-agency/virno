import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/hr/hr_api.dart';
import 'package:oblik/features/hr/hr_journal_page/hr_journal_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_hr.dart';
import '../../../support/test_app.dart';
import 'hr_journal_page_harness.dart';

final _events = [
  {
    'doc': 'd1',
    'docType': 'hr.hire',
    'number': 'ПР-000001',
    'date': '2026-02-09',
    'effectiveDate': '2026-02-09',
    'employee': hrEmp2,
    r'employee$': 'Шевчук Олег Іванович',
    'event': 'HIRE',
    r'event$': 'Прийняття',
    'summary': 'Прийняття на роботу; Оклад: — → 12 000,00',
    'changes': <Object?>[],
  },
  {
    'doc': 'd2',
    'docType': 'hr.vacation',
    'number': 'ВД-000001',
    'date': '2026-03-01',
    'effectiveDate': '2026-03-02',
    'employee': hrEmp1,
    r'employee$': 'Коваленко Ірина Петрівна',
    'event': 'ABSENCE',
    r'event$': 'Відсутність',
    'summary': 'відпустка 02.03.2026–15.03.2026',
    'changes': <Object?>[],
  },
];

void main() {
  test('filterHrEvents by kinds and text', () {
    final all = [for (final e in _events) HrEvent.fromJson(e)];
    expect(
      filterHrEvents(all, types: {'hr.vacation'}).single.number,
      'ВД-000001',
    );
    expect(filterHrEvents(all, search: 'шевч').single.number, 'ПР-000001');
    expect(filterHrEvents(all), hasLength(2));
  });

  testWidgets('hr.event.list of the year to the working period; Enter opens', (
    tester,
  ) async {
    final rpc = hrRpc()..onValue('hr.event.list', _events);
    final app = await pumpApp(tester, rpc, location: '/hr/journal');
    expect(rpc.lastParams('hr.event.list'), {
      'org': orgId,
      'from': '2026-01-01',
      'to': '2026-03-31',
    });
    final page = app.harness(HrJournalPageHarness.kind);
    expect(page.table, showsText('Прийняття'));
    expect(page.table, showsText('Відсутність'));
    // Typing in the list searches.
    await page.keys.typeKeys('ко');
    expect(app.screen, hidesText('ПР-000001'));
    expect(page.table, showsText('ВД-000001'));
    await page.keys.enter();
    expect(app.location, '/documents/d2');
  });
}
