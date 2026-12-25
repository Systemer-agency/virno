// Tests «Розрахунок за активами», the depreciation of a month before closing
// (НП(С)БО 7 п. 26–29; ст. 138.3 ПКУ — unverified):
// `assets.depreciation.preview` by asset in both ledgers, without recording;
// the notes of the server; an empty month; a row opens the card of its asset,
// and the calculation is requested again when the card closes. It is a page of
// the shell, not a dialog: the side menu stays, and «←» and Esc go back to
// where it was opened from.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/features/assets/assets_routes.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'depreciation_preview_page_harness.dart';

const _march = '${AssetsRoutes.depreciation}?period=2026-03';

JsonMap _preview(String period, List<JsonMap> rows, JsonMap totals) => {
  'period': period,
  'rows': rows,
  'totals': totals,
};

JsonMap _row(String id, String name, String accounting, String tax) => {
  'asset': id,
  r'asset$': name,
  'inventoryNumber': '0002',
  r'method$': 'Прямолінійний',
  'expenseAccount': '92',
  'cost': '48000.00',
  'accumulatedBefore': '1000.00',
  'accounting': accounting,
  'tax': tax,
};

/// One asset whose row opens its card; [accounting] is what the server
/// calculates now (a new useful life changes it).
FakeRpc _oneAsset({String Function()? accounting}) => standardRpc()
  ..on(
    'assets.depreciation.preview',
    (p) => _preview(
      asJsonMap(p)['period']! as String,
      [
        _row(
          'a1',
          'Сервер бухгалтерії',
          accounting?.call() ?? '1000.00',
          '800.00',
        ),
      ],
      {'accounting': accounting?.call() ?? '1000.00', 'tax': '800.00'},
    ),
  )
  ..onValue('meta.catalogTypes', [
    ...catalogTypes,
    {
      'code': 'fixed_asset',
      'label': 'Необоротний актив',
      'labelPlural': 'Необоротні активи',
      'hierarchical': false,
      'orgScoped': true,
      'fields': [
        {
          'name': 'inventoryNumber',
          'label': 'Інвентарний номер',
          'kind': 'STRING',
        },
      ],
    },
  ])
  ..onValue('catalog.get', {
    'id': 'a1',
    'type': 'fixed_asset',
    'code': '000000002',
    'name': 'Сервер бухгалтерії',
    'data': {'inventoryNumber': '0002'},
  });

Future<(TestApp, DepreciationPreviewPageHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  String location = _march,
}) async {
  final app = await pumpApp(tester, rpc, location: location);
  return (app, app.screen.depreciationPreview);
}

void main() {
  testWidgets('the assets of the month and the totals of both ledgers', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('assets.depreciation.preview', {
        ..._preview(
          '2026-03',
          [
            {
              ..._row(
                'a1',
                'Автомобіль вантажний (фургон)',
                '6000.00',
                '6000.00',
              ),
              'inventoryNumber': '0003',
              'expenseAccount': '93',
              'cost': '360000.00',
              'accumulatedBefore': '6000.00',
            },
            _row('a2', 'Сервер бухгалтерії', '1000.00', '800.00'),
          ],
          // 6 000.00 + 1 000.00 = 7 000.00; 6 000.00 + 800.00 = 6 800.00.
          {'accounting': '7000.00', 'tax': '6800.00'},
        ),
        'diagnostics': [
          {
            'severity': 'WARNING',
            'code': 'tax_differs',
            'message': 'Податкова амортизація сервера менша за бухгалтерську',
          },
        ],
      });
    final (_, preview) = await _open(tester, rpc);
    expect(rpc.lastParams('assets.depreciation.preview'), {
      'org': orgId,
      'period': '2026-03',
    });
    expect(preview.title, 'Амортизація за березень 2026 (попередньо)');
    expect(preview.table.columnTexts('Актив'), [
      'Автомобіль вантажний (фургон)',
      'Сервер бухгалтерії',
    ]);
    expect(preview.table.columnTexts('Амортизація (ПО)'), [
      '6 000,00',
      '800,00',
    ]);
    expect(
      preview,
      showsText('Податкова амортизація сервера менша за бухгалтерську'),
    );
    expect(
      preview.total.value,
      'Разом: бухгалтерська 7 000,00 грн · податкова 6 800,00 грн',
    );
  });

  testWidgets('a month without assets says so', (tester) async {
    final rpc = standardRpc()
      ..onValue(
        'assets.depreciation.preview',
        _preview('2026-03', [], {'accounting': '0.00', 'tax': '0.00'}),
      );
    final (_, preview) = await _open(tester, rpc);
    expect(preview.table.isEmpty, isTrue);
    expect(preview, showsText('Активів для нарахування амортизації немає'));
    // The empty table still takes the keyboard, so the keys of the page work.
    await preview.keys.refresh();
    expect(rpc.count('assets.depreciation.preview'), 2);
  });

  testWidgets('a row opens the card of its asset (Enter, a double click); '
      'the calculation is asked again when the card closes and shows the new '
      'sum', (tester) async {
    var accounting = '1000.00';
    final rpc = _oneAsset(accounting: () => accounting);
    final (app, preview) = await _open(tester, rpc);
    expect(rpc.count('assets.depreciation.preview'), 1);

    await preview.table.row(0).open();
    final card = app.screen.cardOf('fixed_asset');
    expect(card, isShown);
    expect(rpc.lastParams('catalog.get')['id'], 'a1');

    // The accountant changed the useful life in the card.
    accounting = '1500.00';
    await card.keys.escape();
    expect(app.screen.cardOf('fixed_asset'), isNotShown);
    expect(app.screen.depreciationPreview, isShown);
    expect(rpc.count('assets.depreciation.preview'), 2);
    expect(preview.table.columnTexts('Амортизація (БО)'), ['1 500,00']);
    // The month of the address became the working period: the address is the
    // page alone (shell/month_of_address.dart).
    expect(app.location, AssetsRoutes.depreciation);
  });

  testWidgets('the hint under the title follows the mode of input: the keys '
      'and the mouse, then a finger, whose one touch opens the card', (
    tester,
  ) async {
    final (app, preview) = await _open(tester, _oneAsset());
    expect(
      preview,
      showsTextContaining(
        'Enter чи подвійне клацання по рядку відкриває картку активу',
      ),
    );
    await preview.table.row(0).touch();
    final card = app.screen.cardOf('fixed_asset');
    expect(card, isShown);
    await card.keys.escape();
    expect(
      preview,
      showsTextContaining('Торкніться рядка, щоб відкрити картку активу'),
    );
    expect(preview, hidesTextContaining('подвійне клацання'));
  });

  group('a page of the shell', () {
    testWidgets('opened from «ОЗ і НМА»: the side menu stays, no dialog; Esc '
        'and «←» go back to the section', (tester) async {
      final rpc = _oneAsset();
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.section('assets'),
      );
      await app.shell.openSectionIndex();
      await app.shell
          .sectionItem('processor', 'assets.depreciation.preview')
          .tap();
      // The page shows the working period, so the address carries no month.
      expect(app.location, AssetsRoutes.depreciation);
      final preview = app.screen.depreciationPreview;
      expect(preview.title, 'Амортизація за березень 2026 (попередньо)');
      expect(rpc.lastParams('assets.depreciation.preview'), {
        'org': orgId,
        'period': '2026-03',
      });
      expect(app.shell.sideMenuBesidePage, isTrue);
      expect(app.shell.sideNavigation.selected, 'assets');
      expect(app.screen.has(AppDialogHarness.kind), isFalse);
      expect(preview.backButton, isShown);

      await preview.keys.escape();
      expect(app.screen.has(DepreciationPreviewPageHarness.kind), isFalse);
      expect(app.location, AppRoutes.section('assets'));

      await app.shell.openSectionIndex();
      await app.shell
          .sectionItem('processor', 'assets.depreciation.preview')
          .tap();
      await app.screen.depreciationPreview.backButton.tap();
      expect(app.location, AppRoutes.section('assets'));
    });

    testWidgets('opened directly (a link, a reload): «←» goes to the page of '
        '«ОЗ і НМА»', (tester) async {
      final (app, preview) = await _open(tester, _oneAsset());
      expect(preview.backButton, isShown);
      await preview.backButton.tap();
      expect(app.location, AppRoutes.section('assets'));
    });

    testWidgets('without a month in the address the page shows the working '
        'period; Ctrl+Shift+F5 asks the calculation again; a new working period — its '
        'calculation', (tester) async {
      final rpc = _oneAsset();
      final (app, preview) = await _open(
        tester,
        rpc,
        location: AssetsRoutes.depreciation,
      );
      expect(preview.title, 'Амортизація за березень 2026 (попередньо)');
      expect(rpc.count('assets.depreciation.preview'), 1);
      expect(preview.refreshButton.label, contains('Оновити'));
      await preview.keys.refresh();
      expect(rpc.count('assets.depreciation.preview'), 2);

      // The working period changes in the top bar: the page follows it.
      await app.container.read(workingPeriodProvider.notifier).previous();
      await tester.pumpAndSettle();
      expect(preview.title, 'Амортизація за лютий 2026 (попередньо)');
      expect(rpc.lastParams('assets.depreciation.preview'), {
        'org': orgId,
        'period': '2026-02',
      });
    });

    testWidgets('a month of the address: it becomes the working period, the '
        'page shows its calculation', (tester) async {
      final rpc = _oneAsset();
      final (app, preview) = await _open(
        tester,
        rpc,
        location: '${AssetsRoutes.depreciation}?period=2026-01',
      );
      expect(app.location, AssetsRoutes.depreciation);
      expect(preview.title, 'Амортизація за січень 2026 (попередньо)');
      expect(rpc.lastParams('assets.depreciation.preview'), {
        'org': orgId,
        'period': '2026-01',
      });
    });
  });
}
