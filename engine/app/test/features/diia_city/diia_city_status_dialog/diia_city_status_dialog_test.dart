// Tests «Статус резидента Дія Сіті: новий запис» on its own: the register's
// events (набуття, зміна режиму, втрата), the fields from the model, the checks
// before the call and the field errors of `org.diiaCityStatus.set` (scenario
// `engine-core/diia-city-status`).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/diia_city/diia_city_api.dart';
import 'package:oblik/features/diia_city/diia_city_status_dialog/diia_city_status_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import '../diia_city_fixtures.dart';
import 'diia_city_status_dialog_harness.dart';

Future<DialogAnswer<bool>> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  DiiaCityStatus? current,
  DiiaCityStatus? record,
}) => openDialog<bool>(
  tester,
  (c) => showDiiaCityStatusDialog(
    c,
    org: diiaOrgId,
    current: current,
    record: record,
    today: '2026-11-08',
  ),
  rpc: rpc,
);

DiiaCityStatus _status(JsonMap j) => DiiaCityStatus.fromJson(j);

/// A resident with both flags (case
/// engine-core/diia-city-status-absent-fields-kept).
const _marked = <String, Object?>{
  'validFrom': '2025-10-05',
  'resident': true,
  'statusDate': '2025-10-05',
  'profitRegime': 'GENERAL',
  'qualifiedIncomeOk': true,
  'startup': true,
  'defenceCity': true,
};

void main() {
  testWidgets('acquiring: «Діє з» follows the date of the entry, Ctrl+Enter '
      'writes the record', (tester) async {
    final rpc = diiaRpc();
    final answer = await _open(tester, rpc);
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    expect(dialog.title, 'Статус резидента Дія Сіті: новий запис');
    expect(dialog.event.value, 'Набуття статусу резидента');
    // The labels and the regimes come from the model (meta.infoRegisters).
    expect(
      dialog.field('statusDate').label,
      'Дата внесення до реєстру резидентів Дія Сіті',
    );
    await dialog.field('statusDate').commitText('14.03.2025');
    expect(dialog.field('validFrom'), showsText('14.03.2025'));
    await dialog
        .field('profitRegime')
        .choose('Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)');
    await dialog.keys.submit();
    expect(answer.value, isTrue);
    expect(rpc.lastParams('org.diiaCityStatus.set'), {
      'org': diiaOrgId,
      'validFrom': '2025-03-14',
      'resident': true,
      'statusDate': '2025-03-14',
      'profitRegime': 'SPECIAL',
      'qualifiedIncomeOk': true,
      'startup': false,
      'defenceCity': false,
    });
  });

  testWidgets('the warnings of the rules of the profile are shown before the '
      'dialog closes', (tester) async {
    final rpc = diiaRpc()
      ..on(
        'org.diiaCityStatus.set',
        (p) => {
          ...p,
          'warnings': [
            {
              'field': 'profitRegime',
              'code': 'engine.diia_city_regime_profile',
              'message':
                  'Особливі умови обрано для організації без '
                  'кваліфікаційних доходів.',
              'fix': {
                'kind': 'ACTION',
                'target': 'FIELD',
                'object': 'organization',
                'field': 'qualifiedIncomeOk',
                'how': 'Перевірте частку кваліфікаційних доходів.',
              },
            },
          ],
        },
      );
    final answer = await _open(tester, rpc);
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    await dialog.field('statusDate').commitText('14.03.2025');
    await dialog.keys.submit();
    final shown = ScreenHarness(tester).serverNoticesDialog;
    expect(shown.title, 'Статус Дія Сіті записано з попередженнями');
    expect(shown.notices.codes, ['engine.diia_city_regime_profile']);
    expect(shown.notices.banners.single.details, [
      'Перевірте частку кваліфікаційних доходів.',
    ]);
    await shown.dismiss();
    expect(answer.value, isTrue);
  });

  testWidgets('without the date of the entry the dialog does not call the '
      'server', (tester) async {
    final rpc = diiaRpc();
    final answer = await _open(tester, rpc);
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    await dialog.saveButton.tap();
    expect(answer.closed, isFalse);
    expect(rpc.count('org.diiaCityStatus.set'), 0);
    expect(
      dialog.field('statusDate').errorText,
      contains('дату внесення організації до реєстру'),
    );
    expect(dialog.field('validFrom').errorText, 'Не заповнено поле «Діє з»');
  });

  testWidgets('a resident gets «Зміна режиму» with the other regime and the '
      'date of the entry kept read-only', (tester) async {
    final rpc = diiaRpc(history: diiaHistory);
    final answer = await _open(
      tester,
      rpc,
      current: _status(diiaHistory.first),
    );
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    expect(dialog.event.value, 'Зміна режиму податку на прибуток');
    expect(dialog, showsTextContaining('Чинний запис з 14.03.2025'));
    expect(dialog.field('statusDate').isReadOnly, isTrue);
    expect(dialog.field('statusDate'), showsText('14.03.2025'));
    expect(dialog.field('profitRegime').text, startsWith('Особливі умови'));
    expect(dialog.field('validFrom'), showsText('08.11.2026'));
    await dialog.field('validFrom').commitText('01.01.2026');
    await dialog.keys.submit();
    expect(answer.value, isTrue);
    expect(rpc.lastParams('org.diiaCityStatus.set'), {
      'org': diiaOrgId,
      'validFrom': '2026-01-01',
      'resident': true,
      'statusDate': '2025-03-14',
      'profitRegime': 'SPECIAL',
      'qualifiedIncomeOk': true,
      'startup': false,
      'defenceCity': false,
    });
  });

  testWidgets('the loss of the status writes «не резидент» on the general '
      'conditions', (tester) async {
    final rpc = diiaRpc(history: diiaHistory);
    final answer = await _open(tester, rpc, current: _status(diiaHistory.last));
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    await dialog.event.choose('Втрата статусу резидента');
    expect(dialog.has(FieldHarness.kind), isTrue);
    expect(dialog.fields.map((f) => f.name), ['event', 'validFrom']);
    expect(dialog.note.text, contains('не резидент'));
    await dialog.field('validFrom').commitText('01.12.2026');
    await dialog.keys.submit();
    expect(answer.value, isTrue);
    expect(rpc.lastParams('org.diiaCityStatus.set'), {
      'org': diiaOrgId,
      'validFrom': '2026-12-01',
      'resident': false,
      'profitRegime': 'GENERAL',
      'qualifiedIncomeOk': false,
      'startup': false,
      'defenceCity': false,
    });
  });

  // The flags determine the PDFO and ESV rates; a dialog unaware of them would
  // clear them on every change of a record.
  testWidgets('a saved record with «ч. 3 ст. 5» and «Дефенс Сіті»: both marks '
      'are shown and sent when another field is changed', (tester) async {
    final rpc = diiaRpc(history: [_marked]);
    final answer = await _open(tester, rpc, record: _status(_marked));
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    // The labels from the server (the register of the model).
    expect(dialog.field('startup').label, contains('ч. 3 ст. 5'));
    expect(dialog.field('defenceCity').label, contains('Дефенс Сіті'));
    expect(dialog.field('startup').isChecked, isTrue);
    expect(dialog.field('defenceCity').isChecked, isTrue);
    await dialog.field('qualifiedIncomeOk').toggle();
    await dialog.keys.submit();
    expect(answer.value, isTrue);
    expect(rpc.lastParams('org.diiaCityStatus.set'), {
      'org': diiaOrgId,
      ..._marked,
      'qualifiedIncomeOk': false,
    });
  });

  testWidgets('a new record of a resident starts with the marks in force; '
      'Space clears one from the keyboard', (tester) async {
    final rpc = diiaRpc(history: [_marked]);
    final answer = await _open(tester, rpc, current: _status(_marked));
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    await dialog.field('validFrom').commitText('01.01.2026');
    expect(dialog.field('startup').isChecked, isTrue);
    final focus = ScreenHarness(tester);
    for (var i = 0; i < 6 && focus.focusedFieldName != 'defenceCity'; i++) {
      await dialog.keys.tab();
    }
    expect(focus.focusedFieldName, 'defenceCity');
    await dialog.keys.space();
    await dialog.keys.submit();
    expect(answer.value, isTrue);
    expect(
      rpc.lastParams('org.diiaCityStatus.set'),
      allOf(containsPair('startup', true), containsPair('defenceCity', false)),
    );
  });

  testWidgets('the loss of the status clears both marks', (tester) async {
    final rpc = diiaRpc(history: [_marked]);
    final answer = await _open(tester, rpc, current: _status(_marked));
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    await dialog.event.choose('Втрата статусу резидента');
    expect(dialog.fields.map((f) => f.name), ['event', 'validFrom']);
    await dialog.keys.submit();
    expect(answer.value, isTrue);
    expect(
      rpc.lastParams('org.diiaCityStatus.set'),
      allOf(containsPair('startup', false), containsPair('defenceCity', false)),
    );
  });

  // The record the form reads is the record it writes: a value of the
  // register the model of the client does not know would be lost.
  test('every value of the register goes from the answer to the call', () {
    final values = [
      for (final v in diiaInfoRegisters.single['values']! as List)
        (v as Map)['name'] as String,
    ];
    expect(_marked.keys, containsAll(values));
    expect(_status(_marked).toParams(), _marked);
  });

  testWidgets('field errors of the server stand under the fields, a closed '
      'period above them', (tester) async {
    final rpc = diiaRpc(history: diiaHistory)
      ..onError(
        'org.diiaCityStatus.set',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилки',
          data: {
            'messages': [
              {
                'field': 'statusDate',
                'message': 'Статус набуто 14.03.2025, а запис діє з 01.03.2025: запис не може діяти раніше набуття статусу',
              },
            ],
          },
        ),
      );
    final answer = await _open(tester, rpc);
    final dialog = ScreenHarness(tester)
        .first(DiiaCityStatusDialogHarness.kind);
    await dialog.field('statusDate').commitText('14.03.2025');
    await dialog.field('validFrom').commitText('01.03.2025');
    await dialog.keys.submit();
    expect(answer.closed, isFalse);
    expect(
      dialog.field('statusDate').errorText,
      contains('раніше набуття статусу'),
    );

    rpc.onError(
      'org.diiaCityStatus.set',
      const RpcException(
        code: RpcErrorCode.periodLocked,
        message: 'Період до 30.06.2026 закрито',
      ),
    );
    await dialog.keys.submit();
    expect(answer.closed, isFalse);
    expect(dialog, showsTextContaining('Період до 30.06.2026 закрито'));
  });

  test('the event of a saved record follows the record before it', () {
    final first = _status(diiaHistory.first);
    final second = _status(diiaHistory.last);
    final loss = _status(const {'validFrom': '2026-12-01', 'resident': false});
    expect(DiiaCityEvent.of(first, null), DiiaCityEvent.acquire);
    expect(DiiaCityEvent.of(second, first), DiiaCityEvent.regime);
    expect(DiiaCityEvent.of(loss, second), DiiaCityEvent.loss);
    expect(loss.toParams(), {
      'validFrom': '2026-12-01',
      'resident': false,
      'profitRegime': 'GENERAL',
      'qualifiedIncomeOk': false,
      'startup': false,
      'defenceCity': false,
    });
  });
}
