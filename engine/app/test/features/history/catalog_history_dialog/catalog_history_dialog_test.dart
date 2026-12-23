// History of a catalog item:
// Ctrl+H, the versions, «ЄДРПОУ: було / стало», `version` in catalog.save,
// the conflict 1005 with its author.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import 'catalog_history_dialog_harness.dart';
import '../compare_dialog/compare_dialog_harness.dart';
import '../conflict_dialog/conflict_dialog_harness.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.list', page([]))
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on(
    'catalog.get',
    (p) => {
      ...counterparties.firstWhere((c) => c['id'] == p['id']),
      'version': 2,
    },
  )
  ..on('catalog.save', (p) => {...asJsonMap(p['item']), 'version': 3})
  ..onValue('catalog.version.list', [
    {
      'version': 1,
      'action': 'CREATE',
      'actionLabel': 'Створено',
      'changedAt': '2026-03-01T09:00:00Z',
      'user': {'id': annaId, 'name': 'Анна Коваль'},
    },
    {
      'version': 2,
      'action': 'SAVE',
      'actionLabel': 'Змінено',
      'changedAt': '2026-03-02T09:00:00Z',
      'user': {'id': olegId, 'name': 'Олег Петренко'},
      'summary': {
        'fields': ['ЄДРПОУ'],
      },
    },
  ])
  ..onValue('catalog.version.diff', {
    'entity': 'CATALOG',
    'id': alphaId,
    'type': 'counterparty',
    'fields': [
      {
        'path': 'data.edrpou',
        'label': 'ЄДРПОУ',
        'before': '12345678',
        'after': '87654321',
      },
    ],
    'tables': <JsonMap>[],
    'unchanged': false,
  });

Future<CatalogItemHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(AppRoutes.catalogItem('counterparty', alphaId)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app.catalogItem;
}

void main() {
  testWidgets('Ctrl+H shows the versions; «Порівняти з поточною» '
      'shows ЄДРПОУ «було / стало»', (tester) async {
    final rpc = _rpc();
    final card = await _open(tester, rpc);
    await card.openHistory();
    final history = card.screen.first(CatalogHistoryDialogHarness.kind);
    expect(history, isShown);
    expect(rpc.lastParams('catalog.version.list'), {'id': alphaId});
    expect(card.screen, showsText('Олег Петренко'));
    expect(card.screen, showsText('ЄДРПОУ'));

    await history.versions.selectVersion('Анна Коваль');
    await history.versions.compareWithCurrent();
    expect(rpc.lastParams('catalog.version.diff'), {'id': alphaId, 'from': 1});
    final compare = card.screen.compareDialog;
    expect(compare.diff, showsText('12345678'));
    expect(card.screen, showsText('12345678'));
    expect(card.screen, showsText('87654321'));
  });

  testWidgets('catalog.save carries the version the card was read with; 1005 '
      'opens the conflict dialog', (tester) async {
    final rpc = _rpc();
    final card = await _open(tester, rpc);
    await card.saveFromMenu();
    expect(asJsonMap(rpc.lastParams('catalog.save')['item'])['version'], 2);

    rpc.onError(
      'catalog.save',
      const RpcException(
        code: RpcErrorCode.conflict,
        message:
            'Поки ви редагували «Контрагенти: ТОВ «Альфа»», його змінено: '
            'Олег Петренко, 10:42 (версія 4, у вашій формі — 3).',
        data: {
          'kind': 'CONFLICT',
          'entity': 'CATALOG',
          'id': alphaId,
          'currentVersion': 4,
          'yourVersion': 3,
          'changedBy': {'id': olegId, 'name': 'Олег Петренко'},
        },
      ),
    );
    await card.saveFromMenu();
    final conflict = card.screen.conflictDialog;
    expect(conflict, isShown);
    expect(card.screen, showsText('Елемент змінив інший користувач'));
    await conflict.compare();
    expect(rpc.lastParams('catalog.version.diff'), {
      'id': alphaId,
      'from': 3,
      'to': 4,
    });
    await card.screen.compareDialog.closeCompare();
    rpc.clearCalls();
    await conflict.reload();
    expect(rpc.count('catalog.get'), greaterThanOrEqualTo(1));
  });

  testWidgets('«Відкрити» shows a saved version read-only: «Вміст» and «Що '
      'змінилося»', (tester) async {
    final rpc = _rpc()
      ..on(
        'catalog.version.get',
        (p) => {
          ...counterparties.firstWhere((c) => c['id'] == p['id']),
          'version': p['version'],
        },
      );
    final card = await _open(tester, rpc);
    await card.openHistory();
    final history = card.screen.first(CatalogHistoryDialogHarness.kind);
    await history.versions.selectVersion('Олег Петренко');
    await history.versions.openButton.tap();
    expect(rpc.lastParams('catalog.version.get'), {
      'id': alphaId,
      'version': 2,
    });

    final version = card.screen.first(CatalogVersionDialogHarness.kind);
    expect(version.title, endsWith('— Олег Петренко (лише перегляд)'));
    expect(version.tabs.labels, ['Вміст', 'Що змінилося']);
    expect(version, showsText('ТОВ «Альфа»'));

    await version.tabs.select('Що змінилося');
    expect(rpc.lastParams('catalog.version.diff'), {
      'id': alphaId,
      'from': 1,
      'to': 2,
    });
    expect(version.diff, showsText('87654321'));
  });
}
