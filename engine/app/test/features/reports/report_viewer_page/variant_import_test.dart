import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/reports/report_prefs.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

final _local = {
  ReportStoreKeys.variants: jsonEncode({
    'trial_balance': [
      {
        'name': 'Товари',
        'params': {'account': '28'},
        'withInterval': false,
      },
    ],
  }),
  'session.period': '2026-03',
};

void main() {
  testWidgets(
    'local variants move into the base; the local key is cleared after it',
    (tester) async {
      final rpc = standardRpc()
        ..on('report.variant.import', (p) {
          return [
            {'name': 'Товари', 'id': '0192f000-0000-7000-8000-0000000000b1'},
          ];
        })
        ..on(
          'report.variant.list',
          (p) => p['kind'] == 'PARAMS'
              ? [
                  {
                    'id': '0192f000-0000-7000-8000-0000000000b1',
                    'kind': 'PARAMS',
                    'report': 'trial_balance',
                    'name': 'Товари',
                    'version': 1,
                    'isDefault': false,
                  },
                ]
              : <Object>[],
        );
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/trial_balance',
        store: _local,
      );
      final items = rpc.lastParams('report.variant.import')['items'] as List;
      expect(items.single, {
        'report': 'trial_balance',
        'name': 'Товари',
        'params': {'account': '28'},
        'withInterval': false,
      });
      expect(app.store.getString(ReportStoreKeys.variants), isNull);
      // The menu shows the database's variant.
      final menu = await app.harness(ReportViewerHarness.kind).openVariants();
      expect(menu.item(const Key('variant-Товари')), isShown);
      // Opened by a click, the keyboard is in the menu.
      expect(app.screen.arrowMenu.hasFocusInside, isTrue);
    },
  );

  testWidgets('a failed import keeps the local variants', (tester) async {
    final rpc = standardRpc()
      ..onValue('report.variant.list', const <Object>[])
      ..onError(
        'report.variant.import',
        const RpcException(
          code: RpcErrorCode.network,
          message: 'Немає звʼязку',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance',
      store: _local,
    );
    expect(rpc.count('report.variant.import'), 1);
    expect(app.store.getString(ReportStoreKeys.variants), isNotNull);
    final menu = await app.harness(ReportViewerHarness.kind).openVariants();
    expect(menu.item(const Key('variant-Товари')), isShown);
  });

  testWidgets('a report opened without parameters takes the default variant', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('report.variant.list', [
        {
          'id': '0192f000-0000-7000-8000-0000000000b2',
          'kind': 'PARAMS',
          'report': 'trial_balance',
          'name': 'Каса',
          'version': 2,
          'isDefault': true,
        },
      ])
      ..onValue('report.variant.get', {
        'id': '0192f000-0000-7000-8000-0000000000b2',
        'kind': 'PARAMS',
        'report': 'trial_balance',
        'name': 'Каса',
        'version': 2,
        'spec': {
          'params': {'account': '30'},
          'withInterval': false,
        },
      })
      ..on('report.run', (p) => trialBalanceResult);
    final app = await pumpApp(tester, rpc, location: '/reports/trial_balance');
    await app.report.run();
    final params = rpc.lastParams('report.run')['params'] as Map;
    expect(params['account'], '30');
  });
}
