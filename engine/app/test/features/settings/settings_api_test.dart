import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/bases/bases_api.dart';
import 'package:oblik/features/settings/settings_api.dart';

import '../../support/fake_rpc.dart';

NormVersion p(
  String from, {
  String? to,
  String code = 'min_wage',
  String value = '8647.00',
  BasisKind status = BasisKind.enacted,
}) => NormVersion(
  code: code,
  validFrom: from,
  validTo: to,
  value: value,
  status: status,
);

void main() {
  group('NormVersion', () {
    test('reads «Дія» and «Підстава» of the server; never sends them', () {
      final v = NormVersion.fromJson({
        'code': 'min_wage',
        'validFrom': '2027-01-01',
        'value': '9546.00',
        'status': 'PROPOSED',
        'effect': {
          'code': 'NOT_APPLIED',
          'label': 'Не застосовується',
          'outcome': 'ATTENTION',
          'hint': 'Дата настала',
        },
        'basis': {
          'code': 'PROPOSED',
          'label': 'Проєкт акта',
          'outcome': 'ATTENTION',
        },
      });
      expect(v.effectCode, NormEffect.notApplied);
      expect(v.effect?.label, 'Не застосовується');
      expect(v.effect?.hint, 'Дата настала');
      expect(v.basis?.outcome, ValueOutcome.attention);
      expect(v.toJson().keys, isNot(contains('effect')));
      expect(v.toJson().keys, isNot(contains('basis')));
      expect(p('2026-01-01').effectCode, isNull);
      expect(
        [for (final e in NormEffect.values) e.wire],
        [
          'CURRENT',
          'RESUMES',
          'FUTURE',
          'NOT_APPLIED',
          'OVERRIDDEN',
          'SUPERSEDED',
          'WITHDRAWN',
          'PAST',
        ],
      );
      expect(BasisKind.enacted.label, 'Нормативний акт');
      expect(BasisKind.proposed.label, 'Проєкт акта');
      expect(BasisKind.clarification.wire, 'CLARIFICATION');
    });

    test('wire form omits an empty legal reference', () {
      expect(p('2026-01-01').toJson(), {
        'code': 'min_wage',
        'validFrom': '2026-01-01',
        'value': '8647.00',
        'status': 'ENACTED',
      });
      expect(
        NormVersion.fromJson({
          'code': 'x',
          'validFrom': '2026-01-01',
          'value': '1',
          'status': 'PROPOSED',
          'legalRef': 'ПКУ',
        }).toJson()['legalRef'],
        'ПКУ',
      );
    });

    test('the same row of the history: code, start, layer, kind of basis', () {
      expect(p('2026-01-01').sameRow(p('2026-01-01', value: '1')), isTrue);
      expect(
        p('2026-01-01').sameRow(p('2026-01-01', status: BasisKind.proposed)),
        isFalse,
      );
      expect(p('2026-01-01').sameRow(p('2026-01-01', code: 'x')), isFalse);
    });

    test('missing required fields are format errors', () {
      expect(() => NormVersion.fromJson({'code': 'x'}), throwsFormatException);
    });

    test('the layer, the intervals and the actions of the server', () {
      final v = NormVersion.fromJson({
        'code': 'esv_max_base_mult',
        'validFrom': '2018-01-01',
        'validTo': null,
        'value': '15',
        'valueLabel': '15',
        'status': 'ENACTED',
        'origin': 'BUILTIN',
        'intervals': [
          {'from': '2018-01-01', 'to': '2024-12-31'},
          {'from': '2027-01-01'},
          {'from': '2030-01-01', 'to': '2030-12-31'},
        ],
        'effect': {
          'code': 'RESUMES',
          'label': 'Діятиме знову з 01.01.2027',
          'outcome': 'PENDING',
        },
        'availableActions': [
          {'id': 'acceptBuiltin', 'enabled': false, 'reason': 'Немає права'},
        ],
      });
      expect(v.origin, Origin.builtin);
      expect(v.effectCode, NormEffect.resumes);
      expect(
        v.validToLabel,
        '31.12.2024; знову з 01.01.2027; знову 01.01.2030–31.12.2030',
      );
      expect(v.intervals.first.label, 'з 01.01.2018 по 31.12.2024');
      expect(v.canAcceptBuiltin, isTrue);
      expect(v.canWithdraw, isFalse);
      expect(v.actions.reasonOf('acceptBuiltin'), 'Немає права');
      expect(p('2026-01-01', to: '2026-12-31').validToLabel, '31.12.2026');
    });

    test('a version of the accountant sends its basis decomposed', () {
      const v = NormVersion(
        code: 'min_wage',
        validFrom: '2027-01-01',
        validTo: '2027-12-31',
        value: '9000.00',
        act: 'Закон № 1',
        actDate: '2026-12-01',
        legalRef: 'ст. 8',
        redaction: '2026-12-15',
        note: 'перевірити',
      );
      expect(v.toJson(), {
        'code': 'min_wage',
        'validFrom': '2027-01-01',
        'validTo': '2027-12-31',
        'value': '9000.00',
        'status': 'ENACTED',
        'legalRef': 'ст. 8',
        'act': 'Закон № 1',
        'actDate': '2026-12-01',
        'redaction': '2026-12-15',
        'note': 'перевірити',
      });
    });
  });

  group('NormInfo', () {
    test('the description of a norm, its state on the date and «set»', () {
      final n = NormInfo.fromJson({
        'code': 'vat_rates',
        'label': 'Ставки ПДВ',
        'form': 'LIST',
        'kind': 'LIST',
        'group': 'VAT',
        'groupLabel': 'Податок на додану вартість',
        'columns': [
          {'name': 'code', 'label': 'Код', 'unit': 'CODE'},
          {'name': 'percent', 'label': 'Відсоток', 'unit': 'PERCENT'},
          {'name': 'standard', 'label': 'Основна', 'unit': 'FLAG'},
        ],
        'effective': {
          'code': 'vat_rates',
          'date': '2026-03-20',
          'state': 'IN_FORCE',
          'label': 'перелік: 3 рядки — вбудована версія',
          'valueLabel': 'перелік: 3 рядки',
          'validFrom': '2021-03-01',
          'act': 'Закон № 1115-IX',
          'legalRef': 'пп. «г»',
        },
        'hasOwnVersion': false,
        'availableActions': [
          {'id': 'set', 'enabled': false, 'reason': 'Немає права'},
        ],
      });
      expect(n.isList, isTrue);
      expect(n.canSet, isFalse);
      expect(n.setRefusal, 'Немає права');
      expect(n.effective?.shortLabel, 'перелік: 3 рядки');
      expect(n.effective?.basis, 'Закон № 1115-IX, пп. «г»');
      expect(
        [for (final c in n.columns) c.cell(c.name == 'standard' ? true : '14')],
        ['14', '14', 'так'],
      );
      final off = NormOnDate.fromJson({
        'code': 'x',
        'date': '2026-03-20',
        'state': 'NOT_IN_FORCE',
        'label': 'Норма на 20.03.2026 не діє',
      });
      expect(off.shortLabel, 'не діє');
      expect(off.inForce, isFalse);
    });

    test('the rows of a list; anything else has none', () {
      expect(normRows('[{"code": "20"}, {"code": "7"}]'), [
        {'code': '20'},
        {'code': '7'},
      ]);
      expect(normRows('0.22'), isEmpty);
      expect(normRows('не JSON'), isEmpty);
    });
  });

  group('NormWriteResult', () {
    test('the trial: the closed months, the warning, the right', () {
      final r = NormWriteResult.fromJson({
        'ok': false,
        'trial': true,
        'closedMonths': [
          {
            'org': 'o',
            'orgName': 'ТОВ «Ромашка»',
            'periods': ['2026-03'],
            'restored': ['2026-04'],
          },
        ],
        'warning': 'Після збереження …',
        'mayTouchClosed': false,
        'reason': 'Немає права',
      });
      expect(r.touchesClosed, isTrue);
      expect(r.closedMonths.single.periods, ['2026-03']);
      expect(r.closedMonths.single.restored, ['2026-04']);
      expect(r.mayTouchClosed, isFalse);
      expect(r.reason, 'Немає права');
      expect(const NormWriteResult().touchesClosed, isFalse);
    });
  });

  group('AccountingPolicy', () {
    test('strips org and validFrom but keeps unknown keys', () {
      final a = AccountingPolicy.fromJson({
        'org': 'o',
        'validFrom': '2026-01-01',
        'inventoryMethod': 'FIFO',
        'moduleFlag': true,
      });
      expect(a.validFrom, '2026-01-01');
      expect(a.values, {'inventoryMethod': 'FIFO', 'moduleFlag': true});
    });
  });

  group('SettingsApi', () {
    test('period lock round trip including removal', () async {
      final rpc = FakeRpc()
        ..on('period.lock.set', (q) => {'org': q['org'], 'lockDate': q['date']})
        ..onValue('period.lock.get', {'org': 'o', 'lockDate': null});
      final api = SettingsApi(rpc);
      expect(await api.getLock('o'), isNull);
      expect(await api.setLock('o', '2026-03-31'), '2026-03-31');
      expect(await api.setLock('o', null), isNull);
      expect(rpc.lastParams('period.lock.set'), {'org': 'o', 'date': null});
    });

    test('reset sends the year only with demo data', () async {
      final rpc = FakeRpc()..onValue('system.reset', {'ok': true});
      final api = SettingsApi(rpc);
      await api.reset(seedDemo: false, year: 2026);
      expect(rpc.lastParams('system.reset'), {'seedDemo': false});
      await api.reset(seedDemo: true, year: 2027);
      expect(rpc.lastParams('system.reset'), {'seedDemo': true, 'year': 2027});
    });
  });

  group('demo years', () {
    test('offer 2025…(current − 1), never the current year', () {
      expect(demoYears(2026), [2025]);
      expect(demoYears(2028), [2025, 2026, 2027]);
      expect(demoYears(2025), isEmpty);
    });
  });

  group('normValueLabel: the value of a version as the card shows it', () {
    NormInfo norm({
      String kind = 'DECIMAL',
      String? unit,
      NormForm form = NormForm.value,
    }) => NormInfo(
      code: 'n',
      label: 'Норма',
      kind: NormKind.parse(kind),
      unit: NormUnit.parse(unit),
      form: form,
    );
    test('an amount with groups and kopecks, as the server writes it', () {
      expect(
        normValueLabel(norm(kind: 'AMOUNT', unit: 'UAH'), '9000'),
        '9\u00a0000,00',
      );
      expect(
        normValueLabel(norm(kind: 'AMOUNT', unit: 'UAH'), '8647.5'),
        '8\u00a0647,50',
      );
      expect(normValueLabel(norm(kind: 'AMOUNT'), '864.70'), '864,70');
      expect(normValueLabel(norm(unit: 'UAH_PER_HOUR'), '52'), '52,00');
    });
    test('a rate kept as a fraction in percent, a percent with its sign', () {
      expect(normValueLabel(norm(unit: 'RATE'), '0.22'), '22 %');
      expect(normValueLabel(norm(unit: 'RATE'), '0.015'), '1,5 %');
      expect(normValueLabel(norm(unit: 'PERCENT'), '103.0'), '103 %');
    });
    test(
      'a switch or a flag as yes / no; a variant by its label; other numbers',
      () {
        expect(normValueLabel(norm(form: NormForm.switch_), '1'), 'так');
        expect(normValueLabel(norm(kind: 'INTEGER', unit: 'FLAG'), '0'), 'ні');
        final choice = NormInfo(
          code: 'c',
          label: 'Вибір',
          kind: NormKind.code,
          form: NormForm.choice,
          choices: const [NormVariant(code: 'YEAR', label: 'рік')],
        );
        expect(normValueLabel(choice, 'YEAR'), 'рік');
        expect(
          normValueLabel(norm(kind: 'INTEGER', unit: 'DAYS'), '1825'),
          '1\u00a0825',
        );
        expect(normValueLabel(norm(unit: 'SHARE'), '0.030'), '0,03');
        expect(
          normValueLabel(norm(kind: 'CODE', unit: 'CODE'), '1234'),
          '1234',
        );
      },
    );
  });
}
