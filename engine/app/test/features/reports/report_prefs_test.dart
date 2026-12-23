import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui_prefs.dart';
import 'package:oblik/features/reports/report_prefs.dart';

import '../../support/fake_rpc.dart';

/// With an [rpc] without `ui.prefs.*` (an older server), the browser keeps the
/// favourites.
ProviderContainer _container(MemoryKeyValueStore store, {FakeRpc? rpc}) {
  final c = ProviderContainer(
    overrides: [
      keyValueStoreProvider.overrideWithValue(store),
      rpcProvider.overrideWithValue(rpc ?? FakeRpc()),
    ],
  );
  addTearDown(c.dispose);
  return c;
}

/// A server that keeps one user's preferences, as `ui.prefs.*` does.
FakeRpc _prefsServer(Map<String, Object?> prefs) => FakeRpc()
  ..on('ui.prefs.get', (_) => {'values': prefs})
  ..on('ui.prefs.set', (p) {
    for (final e in asJsonMap(p['values']).entries) {
      if (e.value == null) {
        prefs.remove(e.key);
      } else {
        prefs[e.key] = e.value;
      }
    }
    return {'values': prefs};
  });

/// The favourites after the database preferences have arrived.
Future<List<String>> _loaded(ProviderContainer c) async {
  c.listen(reportPrefsProvider, (_, _) {});
  await c.read(serverPrefsProvider.future);
  // The migration writes after the build.
  await pumpEventQueue();
  return c.read(reportPrefsProvider).favourites;
}

void main() {
  const current = {
    'org': 'org-1',
    r'org$': 'ТОВ «Приклад Трейд»',
    'from': '2026-03-01',
    'to': '2026-03-31',
    'account': '36',
    'bySubconto': 1,
    'counterparty': 'cp-1',
    r'counterparty$': 'ТОВ «Альфа»',
    'empty': null,
  };

  group('variant parameters', () {
    test('organization and interval are not saved by default', () {
      expect(variantParams(current, withInterval: false), {
        'account': '36',
        'bySubconto': 1,
        'counterparty': 'cp-1',
        r'counterparty$': 'ТОВ «Альфа»',
      });
    });

    test('the interval is saved on request', () {
      expect(variantParams(current, withInterval: true), {
        'from': '2026-03-01',
        'to': '2026-03-31',
        'account': '36',
        'bySubconto': 1,
        'counterparty': 'cp-1',
        r'counterparty$': 'ТОВ «Альфа»',
      });
    });

    test('applying keeps organization and interval, resets the rest', () {
      const variant = ReportVariant(
        name: 'Постачальники',
        params: {'account': '63', 'bySubconto': 1},
      );
      expect(applyVariant(current, variant), {
        'org': 'org-1',
        r'org$': 'ТОВ «Приклад Трейд»',
        'from': '2026-03-01',
        'to': '2026-03-31',
        'account': '63',
        'bySubconto': 1,
      });
    });

    test('a variant with an interval replaces the current one', () {
      const variant = ReportVariant(
        name: 'I квартал',
        withInterval: true,
        params: {'from': '2026-01-01', 'to': '2026-03-31', 'account': '281'},
      );
      expect(applyVariant(current, variant), {
        'org': 'org-1',
        r'org$': 'ТОВ «Приклад Трейд»',
        'from': '2026-01-01',
        'to': '2026-03-31',
        'account': '281',
      });
    });

    test('applying never aliases the stored variant', () {
      final variant = ReportVariant(
        name: 'x',
        params: {
          'accounts': ['36', '63'],
        },
      );
      final applied = applyVariant(current, variant);
      (applied['accounts']! as List).add('70');
      expect(variant.params['accounts'], ['36', '63']);
    });
  });

  group('preferences store', () {
    test('favourites toggle and persist in starring order', () {
      final store = MemoryKeyValueStore();
      final c = _container(store);
      final n = c.read(reportPrefsProvider.notifier)
        ..toggleFavourite('trial_balance')
        ..toggleFavourite('account_card')
        ..toggleFavourite('inventory.stock_balance')
        ..toggleFavourite('trial_balance');
      expect(n.state.favourites, ['account_card', 'inventory.stock_balance']);
      expect(c.read(reportPrefsProvider).isFavourite('trial_balance'), isFalse);
      expect(jsonDecode(store.getString(ReportStoreKeys.favourites)!), [
        'account_card',
        'inventory.stock_balance',
      ]);
      // A new session reads them back.
      final again = _container(store);
      expect(again.read(reportPrefsProvider).favourites, [
        'account_card',
        'inventory.stock_balance',
      ]);
    });

    test('variants are saved per report, same name replaces', () {
      final store = MemoryKeyValueStore();
      final c = _container(store);
      c.read(reportPrefsProvider.notifier)
        ..saveVariant(
          'trial_balance',
          const ReportVariant(name: 'Покупці', params: {'account': '36'}),
        )
        ..saveVariant(
          'trial_balance',
          const ReportVariant(name: 'Каса', params: {'account': '30'}),
        )
        ..saveVariant(
          'trial_balance',
          const ReportVariant(name: ' покупці ', params: {'account': '361'}),
        )
        ..saveVariant(
          'account_card',
          const ReportVariant(name: 'Покупці', params: {'account': '361'}),
        );
      final prefs = c.read(reportPrefsProvider);
      expect(
        [
          for (final v in prefs.variantsOf('trial_balance'))
            v.params['account'],
        ],
        ['30', '361'],
      );
      expect(prefs.variantsOf('account_card'), hasLength(1));
      expect(
        c
            .read(reportPrefsProvider.notifier)
            .hasVariant('trial_balance', 'КАСА'),
        isTrue,
      );

      final again = _container(store).read(reportPrefsProvider);
      expect(again.variantsOf('trial_balance').map((v) => v.name), [
        'Каса',
        ' покупці ',
      ]);

      c.read(reportPrefsProvider.notifier)
        ..deleteVariant('trial_balance', 'каса')
        ..deleteVariant('trial_balance', 'Покупці');
      expect(
        c.read(reportPrefsProvider).variants.containsKey('trial_balance'),
        isFalse,
      );
      final stored = jsonDecode(store.getString(ReportStoreKeys.variants)!);
      expect((stored as Map).keys, ['account_card']);
    });

    test('damaged stored data is ignored', () {
      final store = MemoryKeyValueStore({
        ReportStoreKeys.favourites: '{not json',
        ReportStoreKeys.variants: '["wrong shape"]',
      });
      final prefs = _container(store).read(reportPrefsProvider);
      expect(prefs.favourites, isEmpty);
      expect(prefs.variants, isEmpty);

      final partly = MemoryKeyValueStore({
        ReportStoreKeys.favourites: '["a", 5, "", "b"]',
        ReportStoreKeys.variants:
            '{"x": [{"name": "ok", "params": {"a": 1}}, 7]}',
      });
      final p = _container(partly).read(reportPrefsProvider);
      expect(p.favourites, ['a', 'b']);
      expect(p.variantsOf('x').single.name, 'ok');
    });
  });

  group('favourites in the base (defect 5)', () {
    test('they come from the base and a star is written there, not in the '
        'browser', () async {
      final prefs = <String, Object?>{
        'favoriteReports': ['trial_balance'],
      };
      final rpc = _prefsServer(prefs);
      final store = MemoryKeyValueStore();
      final c = _container(store, rpc: rpc);
      expect(await _loaded(c), ['trial_balance']);

      c.read(reportPrefsProvider.notifier).toggleFavourite('account_card');
      expect(c.read(reportPrefsProvider).favourites, [
        'trial_balance',
        'account_card',
      ]);
      await pumpEventQueue();
      expect(rpc.lastParams('ui.prefs.set'), {
        'values': {
          'favoriteReports': ['trial_balance', 'account_card'],
        },
      });
      expect(store.getString(ReportStoreKeys.favourites), isNull);

      // Another computer of the same user: an empty browser, the same database.
      final other = _container(MemoryKeyValueStore(), rpc: rpc);
      expect(await _loaded(other), ['trial_balance', 'account_card']);

      other.read(reportPrefsProvider.notifier).toggleFavourite('trial_balance');
      await pumpEventQueue();
      expect(prefs['favoriteReports'], ['account_card']);
    });

    test('a star stays when the notifier builds again over the same '
        'preferences', () async {
      final rpc = _prefsServer({});
      final store = MemoryKeyValueStore();
      final c = _container(store, rpc: rpc);
      await _loaded(c);
      c.read(reportPrefsProvider.notifier).toggleFavourite('trial_balance');
      // Something else the notifier watches changes.
      c.invalidate(reportPrefsProvider);
      expect(c.read(reportPrefsProvider).favourites, ['trial_balance']);
    });

    test('the favourites of the browser move into the base once and join '
        'its list', () async {
      final prefs = <String, Object?>{
        'favoriteReports': ['account_card'],
      };
      final rpc = _prefsServer(prefs);
      final store = MemoryKeyValueStore({
        ReportStoreKeys.favourites: '["trial_balance", "account_card"]',
      });
      final c = _container(store, rpc: rpc);
      expect(await _loaded(c), ['account_card', 'trial_balance']);
      expect(prefs['favoriteReports'], ['account_card', 'trial_balance']);
      expect(store.getString(ReportStoreKeys.favourites), isNull);
      expect(rpc.count('ui.prefs.set'), 1);

      // The next start does not move anything again.
      final again = _container(store, rpc: rpc);
      expect(await _loaded(again), ['account_card', 'trial_balance']);
      expect(rpc.count('ui.prefs.set'), 1);
    });

    test('a failed move keeps the browser list for the next start', () async {
      final rpc = _prefsServer({})
        ..onError(
          'ui.prefs.set',
          const RpcException(code: RpcErrorCode.internalError, message: 'збій'),
        );
      final store = MemoryKeyValueStore({
        ReportStoreKeys.favourites: '["trial_balance"]',
      });
      final c = _container(store, rpc: rpc);
      expect(await _loaded(c), ['trial_balance']);
      expect(store.getString(ReportStoreKeys.favourites), '["trial_balance"]');
    });

    test('a star given while the move is on its way is not undone by the '
        'move', () async {
      final prefs = <String, Object?>{};
      final server = _prefsServer(prefs);
      final first = Completer<void>();
      var sets = 0;
      final rpc = FakeRpc()
        ..on('ui.prefs.get', (_) => {'values': prefs})
        ..on('ui.prefs.set', (p) async {
          // The move is the first write and answers late.
          if (sets++ == 0) await first.future;
          return server.call('ui.prefs.set', p);
        });
      final store = MemoryKeyValueStore({
        ReportStoreKeys.favourites: '["trial_balance"]',
      });
      final c = _container(store, rpc: rpc);
      expect(await _loaded(c), ['trial_balance']);
      expect(sets, 1);

      c.read(reportPrefsProvider.notifier).toggleFavourite('account_card');
      await pumpEventQueue();
      first.complete();
      await pumpEventQueue();
      c.invalidate(reportPrefsProvider);
      expect(c.read(reportPrefsProvider).favourites, [
        'trial_balance',
        'account_card',
      ]);
    });

    test('after a failed move a star taken off a browser favourite is not '
        'given back by the next build', () async {
      final prefs = <String, Object?>{};
      final server = _prefsServer(prefs);
      var sets = 0;
      final rpc = FakeRpc()
        ..on('ui.prefs.get', (_) => {'values': prefs})
        ..on('ui.prefs.set', (p) {
          // The move fails, the star after it is taken.
          if (sets++ == 0) {
            throw const RpcException(
              code: RpcErrorCode.internalError,
              message: 'збій',
            );
          }
          return server.call('ui.prefs.set', p);
        });
      final store = MemoryKeyValueStore({
        ReportStoreKeys.favourites: '["trial_balance", "account_card"]',
      });
      final c = _container(store, rpc: rpc);
      expect(await _loaded(c), ['trial_balance', 'account_card']);
      expect(store.getString(ReportStoreKeys.favourites), isNotNull);

      c.read(reportPrefsProvider.notifier).toggleFavourite('trial_balance');
      await pumpEventQueue();
      expect(prefs['favoriteReports'], ['account_card']);
      expect(store.getString(ReportStoreKeys.favourites), isNull);
      c.invalidate(reportPrefsProvider);
      expect(c.read(reportPrefsProvider).favourites, ['account_card']);
    });

    test('an older server: the browser keeps them as before', () async {
      final store = MemoryKeyValueStore({
        ReportStoreKeys.favourites: '["trial_balance"]',
      });
      final c = _container(store);
      expect(await _loaded(c), ['trial_balance']);
      c.read(reportPrefsProvider.notifier).toggleFavourite('account_card');
      expect(jsonDecode(store.getString(ReportStoreKeys.favourites)!), [
        'trial_balance',
        'account_card',
      ]);
      expect(UiPrefKeys.favoriteReports, 'favoriteReports');
    });
  });
}
