// Tests «Дія Сіті» under the organization card: the status in force and the
// history with its events and dates. Ins adds a new record, Enter opens a
// record to change it, F9 makes a new record from the selected one.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/features/diia_city/diia_city_api.dart';
import 'package:oblik/features/diia_city/diia_city_status_panel/diia_city_status_panel.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../diia_city_fixtures.dart';
import '../diia_city_status_dialog/diia_city_status_dialog_harness.dart';
import 'diia_city_status_panel_harness.dart';

/// Why a role without «Налаштування обліку» cannot write the status.
const _noSetup =
    'Немає права «Налаштування обліку». Ваші ролі: Керівник. '
    'Зверніться до адміністратора бази.';

void main() {
  testWidgets('without the right to write the status Ins, Enter and F9 are '
      'disabled with the reason of the server', (tester) async {
    final rpc = diiaRpc(history: diiaHistory)
      ..on(
        'api.method',
        (p) => p['name'] == diiaCityStatusSetMethod
            ? {'available': false, 'reason': _noSetup}
            : {'available': true},
      );
    await pumpHost(tester, const DiiaCityStatusPanel(org: diiaOrgId), rpc: rpc);
    final screen = ScreenHarness(tester);
    final panel = screen.first(DiiaCityStatusPanelHarness.kind);
    expect(panel.newButton.isEnabled, isFalse);
    expect(panel.newButton.tooltip, contains(_noSetup));
    await panel.history.insert();
    expect(screen.has(DiiaCityStatusDialogHarness.kind), isFalse);
    expect(screen, showsText(_noSetup));
    await panel.history.select(1);
    await panel.history.openSelected();
    expect(screen.has(DiiaCityStatusDialogHarness.kind), isFalse);
    expect(
      rpc.calls.where((c) => c.method == diiaCityStatusSetMethod),
      isEmpty,
    );
  });

  testWidgets('the status in force and the history with the events', (
    tester,
  ) async {
    await pumpHost(
      tester,
      const DiiaCityStatusPanel(org: diiaOrgId),
      rpc: diiaRpc(history: diiaHistory),
    );
    final panel = ScreenHarness(tester).first(DiiaCityStatusPanelHarness.kind);
    // system.info.get of the standard server: today 2026-03-20.
    expect(panel.current.tone, StatusTone.success);
    expect(
      panel.current.label,
      'Резидент з 14.03.2025 — особливі умови (податок на виведений капітал)',
    );
    expect(panel.history.rowCount, 2);
    expect(panel.history.cell(0, 'Подія').text, 'Набуття статусу резидента');
    expect(
      panel.history.cell(1, 'Подія').text,
      'Зміна режиму податку на прибуток',
    );
    expect(panel.history.cell(1, 'Діє з').text, '01.01.2026');
    // The date of the entry in the register belongs to the acquisition: the
    // change of the regime from 01.01.2026 does not show it as its own date.
    expect(panel.history.cell(0, 'Внесено до реєстру').text, '14.03.2025');
    expect(panel.history.cell(1, 'Внесено до реєстру').text, '');
    expect(
      panel.history.cell(1, 'Режим податку на прибуток').text,
      'Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)',
    );
  });

  testWidgets('without records: «не резидент», Ins adds the acquiring', (
    tester,
  ) async {
    final rpc = diiaRpc();
    await pumpHost(tester, const DiiaCityStatusPanel(org: diiaOrgId), rpc: rpc);
    final panel = ScreenHarness(tester).first(DiiaCityStatusPanelHarness.kind);
    expect(panel.current.label, 'Не резидент Дія Сіті');
    expect(panel.current.tone, StatusTone.neutral);
    expect(panel.history.emptyText, contains('Ins — запис про набуття'));

    await panel.history.insert();
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    expect(dialog.event.value, 'Набуття статусу резидента');
    await dialog.field('statusDate').commitText('14.10.2026');
    await dialog.keys.submit();
    expect(rpc.lastParams('org.diiaCityStatus.set')['validFrom'], '2026-10-14');
    expect(panel.history.rowCount, 1);
    expect(ScreenHarness(tester).snack.message, contains('збережено'));
  });

  testWidgets('without records under a finger: the button «Новий запис», '
      'not Ins (Т14 п. 4)', (tester) async {
    await pumpHost(
      tester,
      const InputModeScope(child: DiiaCityStatusPanel(org: diiaOrgId)),
      rpc: diiaRpc(),
    );
    final panel = ScreenHarness(tester).first(DiiaCityStatusPanelHarness.kind);
    expect(panel.history.emptyText, contains('Ins — запис про набуття'));
    // A finger anywhere in the app turns it to the touch mode.
    await panel.current.touch();
    expect(
      panel.history.emptyText,
      'Записів немає: організація не є резидентом Дія Сіті. '
      'Кнопка «Новий запис» — запис про набуття статусу.',
    );
    expect(panel.newButton.label, 'Новий запис');
    await panel.newButton.touch();
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    expect(dialog.event.value, 'Набуття статусу резидента');
    await dialog.close();
    // The mouse again: the key.
    await panel.current.click();
    expect(panel.history.emptyText, contains('Ins — запис про набуття'));
  });

  testWidgets('Enter opens the selected record to change, F9 a new record '
      'from it', (tester) async {
    final rpc = diiaRpc(history: diiaHistory);
    await pumpHost(tester, const DiiaCityStatusPanel(org: diiaOrgId), rpc: rpc);
    final panel = ScreenHarness(tester).first(DiiaCityStatusPanelHarness.kind);
    await panel.history.select(1);
    await panel.history.openSelected();
    var dialog = ScreenHarness(tester).first(DiiaCityStatusDialogHarness.kind);
    expect(dialog.title, 'Статус резидента Дія Сіті: запис з 01.01.2026');
    expect(dialog.field('validFrom').isReadOnly, isTrue);
    expect(dialog.event.value, 'Зміна режиму податку на прибуток');
    await dialog.close();

    await panel.history.select(0);
    await panel.history.copySelected();
    dialog = ScreenHarness(tester).first(DiiaCityStatusDialogHarness.kind);
    expect(dialog.title, 'Статус резидента Дія Сіті: новий запис');
    expect(dialog, showsTextContaining('Чинний запис з 14.03.2025'));
  });

  test('the status line and the record in force on a date', () {
    final history = [for (final j in diiaHistory) DiiaCityStatus.fromJson(j)];
    expect(statusOn(history, '2025-03-13'), isNull);
    expect(statusOn(history, '2025-12-31')?.validFrom, '2025-03-14');
    expect(statusOn(history, '2026-11-08')?.validFrom, '2026-01-01');
    expect(
      statusLine(history.first, '2025-12-31'),
      'Резидент з 14.03.2025 — загальні умови оподаткування прибутку',
    );
    expect(statusLine(history.first, '2025-03-01'), contains('ще не набуто'));
    expect(
      statusLine(
        DiiaCityStatus.fromJson(const {
          'validFrom': '2026-12-01',
          'resident': false,
        }),
        '2026-12-15',
      ),
      'Не резидент з 01.12.2026',
    );
  });
}
