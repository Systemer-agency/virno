// Settings (norms of the legislation, period lock, accounting policy) and
// database changes polled with `changes.since`.
@Tags(['integration'])
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/change_poller.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/settings/settings_api.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('settings', () {
    late SettingsApi api;
    late String org;
    late int year;

    setUpAll(() async {
      api = SettingsApi(server!.rpc);
      org = await server.orgId();
      year = await server.demoYear();
    });

    test(
      'norms of the legislation: seeded values and a new draft value',
      () async {
        // The states on a date of the minimum wage of 2026.
        const asOf = '2026-06-30';
        final params = [
          for (final code in ['min_wage', 'esv_rate'])
            ...await api.normVersions(code, asOf),
        ];
        NormVersion find(String code, String from, BasisKind status) =>
            params.firstWhere(
              (p) =>
                  p.code == code && p.validFrom == from && p.status == status,
            );
        // Spec §4.10: minimum wage 8 647.00 from 2026-01-01; draft 9 546.00
        // from 2027-01-01.
        expect(
          find('min_wage', '2026-01-01', BasisKind.enacted).value,
          '8647.00',
        );
        expect(
          find('min_wage', '2027-01-01', BasisKind.proposed).value,
          '9546.00',
        );
        expect(
          find(
            'esv_rate',
            params.firstWhere((p) => p.code == 'esv_rate').validFrom,
            BasisKind.enacted,
          ).value,
          '0.22',
        );
        // «Дія» on the date of the states: one value of an act is in force; a
        // draft is never «Діє зараз».
        final current = params
            .where(
              (p) => p.code == 'min_wage' && p.effectCode == NormEffect.current,
            )
            .single;
        expect(current.status, BasisKind.enacted);
        expect(current.effect?.label, 'Діє зараз');
        expect(current.basis?.label, 'Нормативний акт');
        for (final p in params) {
          expect(p.effectCode, isNotNull, reason: '${p.code} ${p.validFrom}');
          if (p.status == BasisKind.proposed) {
            expect(p.effectCode, isNot(NormEffect.current));
            expect(p.basis?.label, 'Проєкт акта');
          }
        }
        // Every norm has its name and area from the server (the client has no
        // table of labels).
        for (final n in await api.norms(asOf)) {
          expect(n.label, isNotEmpty, reason: n.code);
          expect(n.groupLabel, isNotEmpty, reason: n.code);
        }

        const draft = NormVersion(
          code: 'min_wage',
          validFrom: '2030-01-01',
          value: '12000.00',
          status: BasisKind.proposed,
          legalRef: 'Інтеграційний тест: проєкт закону',
        );
        final trial = await api.setNormVersion(draft, trial: true);
        expect(trial.ok, isFalse);
        expect(trial.touchesClosed, isFalse);
        expect((await api.setNormVersion(draft)).ok, isTrue);
        final after = await api.normVersions('min_wage', asOf);
        final saved = after.firstWhere(
          (p) => p.sameRow(draft) && p.origin == Origin.user,
        );
        expect(saved.value, '12000.00');
        expect(saved.legalRef, draft.legalRef);
        expect(saved.effectCode, NormEffect.future);
        expect(saved.effect?.label, 'Діятиме з 01.01.2030');
      },
    );

    test('period lock: move and restore', () async {
      final original = await api.getLock(org);
      expect(original, '$year-12-31');
      expect(await api.setLock(org, '$year-11-30'), '$year-11-30');
      expect(await api.getLock(org), '$year-11-30');
      expect(await api.setLock(org, original), original);
      expect(await api.getLock(org), original);
    });

    test('accounting policy by date', () async {
      final current = await api.policyGet(org, '$year-06-30');
      expect(current.validFrom, '$year-01-01');
      expect(current.values['inventoryMethod'], 'FIFO');
      // The accounts of goods are a section of the core.
      expect(current.values['item_accounts'], {'goodsRevenue': '702'});
      expect(current.values.containsKey('org'), isFalse);

      final future = '${year + 4}-01-01';
      final changed = {...current.values, 'inventoryMethod': 'AVERAGE'};
      final saved = await api.policySet(org, future, changed);
      expect(saved.values['inventoryMethod'], 'AVERAGE');
      expect(
        (await api.policyGet(
          org,
          '${year + 4}-02-01',
        )).values['inventoryMethod'],
        'AVERAGE',
      );
      expect(
        (await api.policyGet(org, '$year-06-30')).values['inventoryMethod'],
        'FIFO',
      );
      // Restore the method from the same date so later runs start alike.
      await api.policySet(org, future, current.values);
    });

    test('the policy form and its order come from the server: the options '
        'of the core are flat clauses, the order is printed', () async {
      final options = await server!.api.policyOptions();
      final core = [
        for (final o in options)
          if (o.flat) o,
      ];
      // The names, hints and clauses of the core are the server's.
      expect(core.map((o) => o.field.name), contains('inventoryMethod'));
      for (final o in core) {
        expect(o.field.label, isNotEmpty, reason: o.field.name);
        expect(
          o.clause?.number,
          matches(RegExp(r'^\d+\.\d+$')),
          reason: o.field.name,
        );
      }
      // The client always asks `{core: true}`: what the server gives without it
      // is not pinned here, so `core: true` may become its default. Every
      // clause has a unique permanent number.
      final numbers = [
        for (final o in options)
          if (o.clause case final c?) c.number,
      ];
      expect(numbers.toSet(), hasLength(numbers.length));
      // The details of the order are options without a clause.
      final place = options.firstWhere(
        (o) => o.module == 'engine' && o.field.name == 'orderPlace',
      );
      expect(place.clause, isNull);

      final date = '$year-06-30';
      final order = await server.api.reportRun('accounting_policy', {
        'org': org,
        'date': date,
      });
      expect(order.rows, isNotEmpty);
      final pdf = await server.api.printReport('accounting_policy', {
        'org': org,
        'date': date,
      });
      expect(pdf.isPdf, isTrue);
      expect(pdf.pages, greaterThan(0));
    });

    test('invalid values are rejected with Ukrainian messages', () async {
      await expectLater(
        api.setLock(org, '31.12.2026'),
        throwsA(
          isA<RpcException>().having((e) => e.message, 'message', isNotEmpty),
        ),
      );
      await expectLater(
        api.policySet(org, '${year + 4}-01-01', {'inventoryMethod': 'lifo'}),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', RpcErrorCode.validation)
              .having(
                (e) => e.message,
                'message',
                // The option and its values by the labels of the policy form.
                'Оцінка запасів при вибутті: значення «lifo» не підходить. '
                    'Допустимі значення: FIFO — ФІФО; '
                    'AVERAGE — Середньозважена собівартість',
              ),
        ),
      );
    });
  }, skip: skip);

  group('notifications', () {
    test('a change of the base arrives with the poll', () async {
      final live = ChangePoller(rpc: server!.rpc)..start();
      addTearDown(live.dispose);
      await live.statusChanges
          .firstWhere((s) => s == LiveStatus.connected)
          .timeout(const Duration(seconds: 5));
      final saved = Completer<ChangeNotification>();
      final sub = live.changes.listen((c) {
        if (c.isCatalog && !saved.isCompleted) saved.complete(c);
      });
      addTearDown(sub.cancel);
      final item = await server.api.catalogSave(
        'warehouse',
        CatalogItem(
          name: 'Склад сповіщень ${LiveServer.uniqueSuffix()}',
          data: {'kind': 'RETAIL'},
        ),
      );
      final change = await saved.future.timeout(const Duration(seconds: 5));
      expect(change.entity, 'CATALOG');
      expect(change.id, item.id);
      expect(change.action, 'SAVED');

      final posted = Completer<ChangeNotification>();
      final docSub = live.changes.listen((c) {
        if (c.isDocument && c.action == 'POSTED' && !posted.isCompleted) {
          posted.complete(c);
        }
      });
      addTearDown(docSub.cancel);
      final month = await server.openMonth();
      final doc = await server.api.docSave(
        (await server.api.docNew('manual_operation', await server.orgId()))
            .copyWith(
              date: month.fromIso,
              comment: 'Інтеграційний тест: сповіщення',
            )
            .withRowInserted('entries', 0, {
              'dr': '92',
              // Uses an account without required analytics (661 needs the
              // employee, Інструкція № 291 рах. 66; 471 needs the expense item
              // of the vacation provision).
              'cr': '474',
              'amount': '2.00',
            }),
        post: true,
      );
      final event = await posted.future.timeout(const Duration(seconds: 5));
      expect(event.id, doc.id);
    });
  }, skip: skip);
}
