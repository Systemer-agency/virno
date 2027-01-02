import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/regforms/regforms_models.dart';
import 'package:oblik/features/regforms/regforms_output.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'regforms_page_harness.dart';

/// Records what the screen saves, prints and picks.
class FakeOutput extends RegOutput {
  final saved = <(String, List<int>, String)>[];
  final printed = <String>[];
  PickedFile? toPick;

  @override
  Future<String> save(String fileName, List<int> bytes, String mimeType) async {
    saved.add((fileName, bytes, mimeType));
    return 'Файл збережено: $fileName';
  }

  @override
  Future<String> print(String html) async {
    printed.add(html);
    return 'Документ передано на друк';
  }

  @override
  Future<PickedFile?> pick() async => toPick;
}

const fileName = '26590012345678J0200126100000000110202626590.XML';

/// The VAT return J0200126 with Д1 and the profit tax return J0100130 as the
/// modules register them (`regforms.form.list`), on the tabs the server puts
/// them on (`area`, `areaLabel`). The server determines the filing state of a
/// period from the submission journal (`regforms.form.list` →
/// `taxStatus[].filing`), and the grid paints only that state.
JsonMap filingJson(
  String period,
  String state,
  String label, {
  String form = 'J0200126',
  String? filedOn,
  String? receipt,
  String? filedBy,
  String? exportedOn,
  bool marked = false,
}) => {
  'form': form,
  'period': period,
  'state': state,
  'stateLabel': label,
  'filedOn': ?filedOn,
  'receipt': ?receipt,
  'filedBy': ?filedBy,
  'exportedOn': ?exportedOn,
  if (marked) 'marked': true,
  'filings': state == 'FILED' ? 1 : 0,
};

/// The periods of 2026 of the VAT return with their filing: January filed by
/// the receipt of its file, February exported, the rest not filed.
final vatTaxStatus = [
  for (var m = 1; m <= 12; m++)
    {
      'period': '2026-${m.toString().padLeft(2, '0')}',
      'statuses': [
        {'taxSystem': 'GENERAL', 'vatPayer': true},
      ],
      'filing': switch (m) {
        1 => filingJson(
          '2026-01',
          'FILED',
          'подано',
          filedOn: '2026-02-18',
          receipt: '9200000001',
          filedBy: 'EXPORT',
        ),
        2 => filingJson(
          '2026-02',
          'EXPORTED',
          'XML вивантажено',
          exportedOn: '2026-03-10',
        ),
        _ => filingJson(
          '2026-${m.toString().padLeft(2, '0')}',
          'NOT_FILED',
          'не подано',
        ),
      },
    },
];

final formsJson = [
  {
    'code': 'J0200126',
    'taxStatus': vatTaxStatus,
    'title': 'Податкова декларація з податку на додану вартість',
    'module': 'vat',
    'area': 'vat',
    'areaLabel': 'ПДВ',
    'norm': 'наказ МФУ від 28.01.2016 № 21 у ред. наказу від 09.08.2024 № 400',
    'periodKinds': ['MONTH'],
    'validFrom': '2024-10',
    'states': ['ORIGINAL', 'NEW'],
    'annexes': [
      {
        'code': 'J0200526',
        'title': 'Додаток 1',
        // The annex is not a registered form: its lines come with the package.
        'fields': [
          {
            'tag': 'R021G6',
            'line': '2.1 гр. 6',
            'label': 'Податок постачальників, що не зареєстрували ПН',
          },
        ],
      },
    ],
    'linked': <Object?>[],
    'fields': [
      {'tag': 'R11GB', 'line': '1.1', 'label': 'ПДВ за основною ставкою'},
      {'tag': 'R180GB', 'line': '18', 'label': 'Сума ПДВ до сплати'},
    ],
  },
  {
    'code': 'J0100130',
    'title': 'Податкова декларація з податку на прибуток підприємства',
    'module': 'closing',
    'area': 'closing',
    'areaLabel': 'Податок на прибуток',
    'norm': 'наказ МФУ від 20.10.2015 № 897',
    'periodKinds': ['QUARTER', 'HALF_YEAR', 'NINE_MONTHS', 'YEAR'],
    'states': ['ORIGINAL', 'NEW', 'CLARIFYING'],
    'annexes': <Object?>[],
    'linked': [
      {'code': 'J0901107', 'title': 'Фінансова звітність малого підприємства'},
    ],
  },
];

JsonMap buildJson({
  String state = 'ORIGINAL',
  bool ok = true,
  JsonMap? previous,
  String? filedBefore,
  List<JsonMap> issues = const [],
}) => {
  'form': 'J0200126',
  'title': 'Податкова декларація з податку на додану вартість',
  'period': '2026-03',
  'periodLabel': 'березень 2026',
  'state': state,
  'cDocType': state == 'ORIGINAL' ? 0 : 1,
  'ok': ok,
  'files': [
    {
      'form': 'J0200126',
      'title': 'Податкова декларація з податку на додану вартість',
      'role': 'MAIN',
      'fileName': fileName,
      'cDocType': 0,
      'cDocCnt': 1,
      'state': state,
      'xml':
          '<?xml version="1.0" encoding="windows-1251"?><DECLAR><DECLARBODY>'
          '<R11GB>20025</R11GB><R180GB>4477</R180GB></DECLARBODY></DECLAR>',
      'data': {
        'code': 'J0200126',
        'values': {'R11GB': '20025', 'R180GB': '4477', 'HD1': true},
        'rows': <String, Object?>{},
      },
    },
    {
      'form': 'J0200526',
      'title': 'Додаток 1',
      'role': 'ANNEX',
      'fileName': '26590012345678J0200526100000000110202626590.XML',
      'cDocType': 0,
      'cDocCnt': 1,
      'state': state,
      'xml': '<?xml version="1.0" encoding="windows-1251"?><DECLAR/>',
      'data': {
        'code': 'J0200526',
        'values': {'R021G6': '60000'},
        'rows': {
          'T21RXXXXG2': {'1': '111111111111'},
          'T21RXXXXG6': {'1': '45000.30'},
        },
      },
    },
  ],
  'issues': issues,
  'previous': ?previous,
  'filedBefore': ?filedBefore,
  'fingerprint': 'f-$state',
};

JsonMap submissionJson({
  String id = '0192f000-0000-7000-8000-00000000aa01',
  String status = 'EXPORTED',
  String statusLabel = 'вивантажено',
  String period = '2026-02',
  String periodLabel = 'лютий 2026',
}) => {
  'id': id,
  'packageId': id,
  'org': orgId,
  'form': 'J0200126',
  'packageForm': 'J0200126',
  'title': 'Податкова декларація з податку на додану вартість',
  'role': 'MAIN',
  'period': period,
  'periodLabel': periodLabel,
  'state': 'ORIGINAL',
  'cDocType': 0,
  'cDocCnt': 1,
  'fileName': fileName,
  'size': 512,
  'sha256': 'x',
  'dFill': '2026-03-10',
  'status': status,
  'statusLabel': statusLabel,
  'createdAt': '2026-03-10T10:00:00Z',
};

FakeRpc regRpc({List<JsonMap>? journal}) {
  final rpc = standardRpc()
    ..onValue('regforms.form.list', formsJson)
    ..on(
      'regforms.submission.list',
      (_) =>
          journal ??
          [
            submissionJson(),
            submissionJson(
              id: '0192f000-0000-7000-8000-00000000aa02',
              period: '2026-01',
              periodLabel: 'січень 2026',
              status: 'ACCEPTED',
              statusLabel: 'прийнято ДПС',
            ),
          ],
    )
    ..on('regforms.preview', (p) => buildJson(state: p['state'] as String))
    ..on(
      'regforms.export',
      (p) => {
        'packageId': '0192f000-0000-7000-8000-00000000aa03',
        'submissions': [submissionJson(period: '2026-03')],
        'fileName': 'J0200126.zip',
        'contentType': 'application/zip',
        'size': 3,
        'base64': base64Encode([1, 2, 3]),
      },
    );
  return rpc;
}

void main() {
  testWidgets('the grid shows forms by module and the journal statuses', (
    tester,
  ) async {
    final rpc = regRpc();
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    expect(app.screen, showsText('Регламентована звітність', times: null));
    expect(page.formCard('J0200126'), isShown);
    expect(page.formCard('J0100130'), isShown);
    expect(app.screen, showsText('ПДВ', times: null));
    expect(app.screen, showsText('Податок на прибуток', times: null));
    // A monthly form has 12 cells, and the profit tax form has І кв., півріччя,
    // 9 міс. and рік.
    expect(page.cell('J0200126', '2026-12'), isShown);
    expect(page.cell('J0100130', '2026-H1'), isShown);
    expect(page.cell('J0100130', '2026-Y'), isShown);
    // The cells say what the server judged from the journal.
    expect(page.cell('J0200126', '2026-02'), showsText('XML вивантажено'));
    expect(page.cell('J0200126', '2026-01'), showsText('подано'));
    expect(rpc.lastParams('regforms.submission.list'), {
      'org': orgId,
      'year': 2026,
    });

    // The module filter.
    await page.filterModule('vat');
    expect(page.formCard('J0100130'), isNotShown);
  });

  // The cells of the months carry identifiers, so an agent that drives the
  // screen need not look them up by the role and the name of a button.
  testWidgets('the identifiers of the screen: the cards of the forms, the '
      'cells of the periods with their statuses, the tabs, the package and '
      'its values are read by their addresses', (tester) async {
    final app = await pumpApp(tester, regRpc(), location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    final screen = app.screen;
    expect(
      screen.semanticsIds,
      containsAll([
        'page:/regforms',
        'action:regforms-year-prev',
        'status:regforms-year',
        'action:regforms-year-next',
        'tab:regforms-view-forms',
        'tab:regforms-view-journal',
        'tab:regforms-module-all',
        'tab:regforms-module-vat',
        'item:form:J0200126',
        'item:form:J0100130',
        'action:regforms-cell-J0200126-2026-01',
        'action:regforms-cell-J0200126-2026-12',
        'action:regforms-cell-J0100130-2026-H1',
      ]),
    );
    expect(screen.semanticsTextOf('status:regforms-year'), '2026');
    // The status of a period is read from its cell.
    expect(
      screen.semanticsTextOf('action:regforms-cell-J0200126-2026-01'),
      allOf(contains('Січ'), contains('подано')),
    );
    expect(
      screen.semanticsTextOf('action:regforms-cell-J0200126-2026-03'),
      contains('не подано'),
    );
    expect(
      screen.semanticsTextOf('item:form:J0200126'),
      contains('Податкова декларація з податку на додану вартість'),
    );

    // The package of a period has identifiers too: what it is, its summary, its
    // tabs and its values.
    await page.openCell('J0200126', '2026-03');
    expect(
      screen.semanticsIds,
      containsAll([
        'status:regforms-package',
        'action:regforms-package-close',
        'tab:regforms-state-original',
        'tab:regforms-state-newReport',
        'status:regforms-summary',
        'tab:regforms-tab-figures',
        'tab:regforms-tab-issues',
        'status:regforms-file',
        'grid:regforms.values',
        'grid:regforms.values/0/line',
        'grid:regforms.values/0/tag',
        'grid:regforms.values/0/value',
      ]),
    );
    expect(
      screen.semanticsTextOf('status:regforms-package'),
      allOf(contains('J0200126'), contains('березень 2026')),
    );
    expect(
      screen.semanticsTextOf('status:regforms-summary'),
      contains('Форму сформовано без помилок'),
    );
    // The value of the line 1.1 by its tag.
    final tags = <String, String>{
      for (var r = 0; screen.hasId('grid:regforms.values/$r/tag'); r++)
        screen.semanticsTextOf('grid:regforms.values/$r/tag'): screen
            .semanticsTextOf('grid:regforms.values/$r/value'),
    };
    expect(tags['R11GB'], '20025');
  });

  testWidgets('the screen of a module whose forms the user may not view '
      'asks with its tab and shows «Немає доступу» with the reason, not «no '
      'forms»', (tester) async {
    const reason =
        'Немає права «Перегляд» для форми звітності «Податковий розрахунок». '
        'Ваші ролі: Казначей (банк і каса).';
    final rpc = regRpc()
      ..onError(
        'regforms.form.list',
        const RpcException(
          code: RpcErrorCode.auth,
          message: reason,
          data: {'kind': 'FORBIDDEN', 'reason': 'NO_PERMISSION'},
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?module=payroll',
    );
    final page = app.harness(RegformsPageHarness.kind);
    expect(rpc.lastParams('regforms.form.list')['area'], 'payroll');
    expect(page.errorPanel.isNoAccess, isTrue);
    expect(page.errorPanel, showsText(reason));
    expect(app.screen, hidesText('ще немає форм'));
  });

  testWidgets('a tab is named as the server names it, not by its code', (
    tester,
  ) async {
    final rpc = regRpc()
      ..onValue('regforms.form.list', [
        ...formsJson,
        {
          'code': 'J0111111',
          'title': 'Податкова декларація з плати за землю',
          'module': 'localtax',
          'moduleLabel': 'Місцеві податки',
          'area': 'localtax',
          'areaLabel': 'Місцеві податки',
          'periodKinds': ['YEAR'],
          'states': ['ORIGINAL'],
          'annexes': <Object?>[],
          'linked': <Object?>[],
        },
      ]);
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    expect(page.moduleTab('localtax'), showsText('Місцеві податки'));
    expect(app.screen, hidesText('localtax'));
    expect(page.moduleTab('closing'), showsText('Податок на прибуток'));
  });

  testWidgets(
    'the forms of Держстат share one tab «Держстат», whichever module registers them: the server places them there',
    (tester) async {
      JsonMap stat(String code, String title, String module) => {
        'code': code,
        'title': title,
        'module': module,
        'area': 'derzhstat',
        'areaLabel': 'Держстат',
        'periodKinds': ['YEAR'],
        'states': ['ORIGINAL'],
        'annexes': <Object?>[],
        'linked': <Object?>[],
      };
      final rpc = regRpc()
        ..onValue('regforms.form.list', [
          ...formsJson,
          stat('S0301016', '1-ПВ', 'payroll'),
          stat('S0220104', '9-ЗЕЗ', 'trade'),
          stat('S0400124', '1-підприємництво', 'closing'),
        ]);
      final app = await pumpApp(tester, rpc, location: '/regforms');
      final page = app.harness(RegformsPageHarness.kind);
      expect(page.moduleTab('derzhstat'), showsText('Держстат'));
      expect(page.moduleTab('payroll'), isNotShown);
      expect(page.moduleTab('trade'), isNotShown);
      await page.filterModule('derzhstat');
      expect(page.formCard('S0301016'), isShown);
      expect(page.formCard('S0220104'), isShown);
      expect(page.formCard('S0400124'), isShown);
      expect(page.formCard('J0100130'), isNotShown);
      await page.filterModule('closing');
      expect(page.formCard('S0400124'), isNotShown);
      expect(page.formCard('J0100130'), isShown);
    },
  );

  testWidgets('the financial statements share the tab and the screen of the '
      'profit tax (module `statements`)', (tester) async {
    List<Object?> forms() => [
      ...formsJson,
      {
        'code': 'J0901107',
        'title': 'Фінансова звітність малого підприємства',
        'module': 'statements',
        'moduleLabel': 'Фінансова звітність',
        'area': 'closing',
        'areaLabel': 'Податок на прибуток',
        'periodKinds': ['QUARTER', 'HALF_YEAR', 'NINE_MONTHS', 'YEAR'],
        'states': ['ORIGINAL'],
        'annexes': <Object?>[],
        'linked': <Object?>[],
      },
    ];
    final rpc = regRpc()..onValue('regforms.form.list', forms());
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    expect(page.moduleTab('statements'), isNotShown);
    await page.filterModule('closing');
    expect(page.formCard('J0100130'), isShown);
    expect(page.formCard('J0901107'), isShown);
    expect(page.formCard('J0200126'), isNotShown);
  });

  testWidgets('the screen of the forms of «Закриття» lists the statements', (
    tester,
  ) async {
    final rpc = regRpc()
      ..onValue('regforms.form.list', [
        ...formsJson,
        {
          'code': 'J0901107',
          'title': 'Фінансова звітність малого підприємства',
          'module': 'statements',
          'area': 'closing',
          'areaLabel': 'Податок на прибуток',
          'periodKinds': ['YEAR'],
          'states': ['ORIGINAL'],
          'annexes': <Object?>[],
          'linked': <Object?>[],
        },
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?module=closing',
    );
    final page = app.harness(RegformsPageHarness.kind);
    expect(page.formCard('J0100130'), isShown);
    expect(page.formCard('J0901107'), isShown);
    expect(page.formCard('J0200126'), isNotShown);
  });

  testWidgets('a cell builds the package, Ctrl+S exports, Ctrl+P prints', (
    tester,
  ) async {
    final rpc = regRpc();
    final output = FakeOutput();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('J0200126', '2026-03');
    expect(rpc.lastParams('regforms.preview'), {
      'org': orgId,
      'form': 'J0200126',
      'period': '2026-03',
      'state': 'ORIGINAL',
    });
    // The values carry the line codes of the paper form.
    expect(app.screen, showsText('ПДВ за основною ставкою'));
    expect(app.screen, showsText('1.1'));
    expect(app.screen, showsText('20025'));
    expect(app.screen, showsText('Х'), reason: 'a mark of the form');
    expect(app.screen, showsTextContaining('Форму сформовано без помилок'));
    expect(page.package.exportButton, showsText('Завантажити ZIP'));
    expect(page.package.exportButton.tooltip, contains('(Ctrl+S)'));

    // The annex: its table, its single values with the lines the package
    // describes.
    await page.package.openFile('J0200526', 1);
    expect(app.screen, showsText('2.1 гр. 6'));
    expect(
      app.screen,
      showsText('Податок постачальників, що не зареєстрували ПН'),
    );
    expect(app.screen, showsText('111111111111'));
    expect(app.screen, showsText('45${' '}000,30'));

    rpc.clearCalls();
    await page.keys.save();
    expect(rpc.lastParams('regforms.export')['form'], 'J0200126');
    // The files the accountant saw: the fingerprint of the build shown.
    expect(rpc.lastParams('regforms.export')['fingerprint'], 'f-ORIGINAL');
    expect(output.saved.single.$1, 'J0200126.zip');
    expect(output.saved.single.$2, [1, 2, 3]);
    expect(output.saved.single.$3, 'application/zip');
    expect(page.package.exportedNote, isShown);
    expect(
      rpc.count('regforms.submission.list'),
      greaterThan(0),
      reason: 'refreshed',
    );

    await page.keys.printForm();
    final html = output.printed.single;
    expect(html, contains('J0200126'));
    expect(html, contains('ПДВ за основною ставкою'));
    expect(html, contains('березень 2026'));
    expect(html, contains('Не є бланком звітності'));
    expect(html, contains('ТОВ «Приклад Трейд»'));
  });

  // A package must open with the focus on a node that has an identifier;
  // otherwise the agent does not know where the keyboard is.
  testWidgets('the package opens with the keyboard on its first control, a '
      'node with an identifier; Ctrl+S acts from there', (tester) async {
    final rpc = regRpc();
    final output = FakeOutput();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('J0200126', '2026-03');
    // The focus is on a control of the panel, not on the page around the
    // panel's node.
    final focused = page.focusedSemanticsId;
    expect(focused, isNotNull);
    expect(focused, isNot(startsWith('page:')));
    expect(focused, isNot('action:regforms-package-close'));
    expect(page.package.hasFocus, isTrue);
    await page.keys.save();
    expect(rpc.count('regforms.export'), 1);
  });

  testWidgets('a period that has not ended — a warning '
      'in the panel and Ctrl+S asks to confirm', (tester) async {
    const warning =
        'Звітний період «березень 2026» ще не закінчився (сьогодні '
        '20.03.2026): звітність за період подається після його останнього '
        'дня 31.03.2026 (п. 49.18 ПКУ), тож показники ще неповні.';
    final rpc = regRpc()
      ..on(
        'regforms.preview',
        (p) => {
          ...buildJson(state: p['state'] as String),
          'periodNotEnded': warning,
        },
      );
    final output = FakeOutput();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('J0200126', '2026-03');
    expect(page.package.periodNotEndedNote, showsText(warning));

    await page.keys.save();
    final dialog = page.package.periodNotEndedDialog;
    expect(dialog, showsTextContaining('(п. 49.18 ПКУ)'));
    await dialog.cancel();
    expect(rpc.count('regforms.export'), 0);

    await page.keys.save();
    await page.package.periodNotEndedDialog.confirm();
    expect(rpc.lastParams('regforms.export')['form'], 'J0200126');
    expect(output.saved.single.$1, 'J0200126.zip');
  });

  testWidgets('a VAT return that does not match the books — a warning '
      'in the panel, Ctrl+S asks to confirm and exports with the texts seen', (
    tester,
  ) async {
    const warning =
        'Декларація з ПДВ за жовтень 2026: податкові зобов\'язання '
        '(рядки 1–7, з яких складається рядок 9, до округлення) — 200,00 грн, '
        'а в обліку (Кт 641 (ПДВ) — податкові зобов\'язання) — 250,00 грн '
        '(різниця -50,00 грн)';
    final rpc = regRpc()
      ..on(
        'regforms.preview',
        (p) => {
          ...buildJson(state: p['state'] as String),
          'confirm': [warning],
        },
      );
    final output = FakeOutput();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('J0200126', '2026-03');
    expect(page.package.confirmNote, showsTextContaining('різниця -50,00'));

    await page.keys.save();
    final dialog = page.package.confirmDialog;
    expect(dialog, showsTextContaining('а в обліку'));
    await dialog.cancel();
    expect(rpc.count('regforms.export'), 0);

    await page.keys.save();
    await page.package.confirmDialog.confirm();
    // The server exports only if the warnings the accountant saw are confirmed
    // word for word.
    expect(rpc.lastParams('regforms.export')['confirmed'], [warning]);
    expect(output.saved.single.$1, 'J0200126.zip');
  });

  testWidgets('a package without warnings to confirm exports at once, '
      'without confirmed', (tester) async {
    final rpc = regRpc();
    final output = FakeOutput();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('J0200126', '2026-03');
    expect(page.package.confirmNote.exists, isFalse);
    await page.keys.save();
    expect(rpc.lastParams('regforms.export').containsKey('confirmed'), isFalse);
  });

  testWidgets('a quarterly form shows a line by the '
      'months of the quarter — the third month with its sum — above the '
      'requisites, as the blank does', (tester) async {
    final rpc = regRpc()
      ..onValue('regforms.form.list', [
        ...formsJson,
        {
          'code': 'F0500111',
          'title': 'Податковий розрахунок (ФОП, щокварталу)',
          'module': 'payroll',
          'area': 'payroll',
          'areaLabel': 'Зарплата',
          'norm': 'наказ Мінфіну від 13.01.2015 № 4',
          'periodKinds': ['QUARTER'],
          'validFrom': '2026-03',
          'states': ['ORIGINAL'],
          'annexes': <Object?>[],
          'linked': <Object?>[],
          'graphs': [
            {'code': '3', 'label': '1-й місяць кварталу'},
            {'code': '4', 'label': '2-й місяць кварталу'},
            {'code': '5', 'label': '3-й місяць кварталу'},
          ],
          'fields': [
            for (final g in ['3', '4', '5'])
              {
                'tag': 'R0101G$g',
                'line': '1',
                'graph': g,
                'label': 'Сума нарахованого доходу',
              },
          ],
        },
      ])
      ..on(
        'regforms.preview',
        (p) => {
          ...buildJson(),
          'form': 'F0500111',
          'period': '2026-Q4',
          'periodLabel': 'IV квартал 2026',
          'files': [
            {
              'form': 'F0500111',
              'title': 'Податковий розрахунок (ФОП, щокварталу)',
              'role': 'MAIN',
              'fileName': 'F0500111.XML',
              'state': 'ORIGINAL',
              'xml': '<DECLAR/>',
              'requisites': [
                {'tag': 'HNAME', 'label': 'Найменування (ПІБ)'},
                {'tag': 'HTIN', 'label': 'Податковий номер (ЄДРПОУ, РНОКПП)'},
              ],
              'data': {
                'code': 'F0500111',
                // The employee worked in the third month only.
                'values': {
                  'R0101G5': '140964.94',
                  'HNAME': 'Петренко Іван Іванович',
                  'HTIN': '1234567899',
                },
                'rows': <String, Object?>{},
              },
            },
          ],
        },
      );
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('F0500111', '2026-Q4');
    final screen = app.screen;
    expect(screen.semanticsTextOf('grid:regforms.values/0/line'), '1');
    expect(
      screen.semanticsTextOf('grid:regforms.values/0/label'),
      'Сума нарахованого доходу',
    );
    expect(
      screen.semanticsTextOf('grid:regforms.values/0/g5'),
      matches(RegExp(r'^140\s964,94$')),
    );
    // The columns carry the months of the form, not the tags of the XSD.
    expect(page.package.lines, showsText('гр. 5 3-й місяць кварталу'));
    expect(page.package.lines, isNot(showsText('R0101G5')));
    // The lines of the form are above the header requisites.
    expect(
      page.package.lines.rect.bottom,
      lessThanOrEqualTo(page.package.requisites.rect.top),
    );
    // The header details are shown by name, not by their XSD tags.
    expect(
      screen.semanticsTextOf('grid:regforms.requisites/0/name'),
      'Найменування (ПІБ)',
    );
    expect(page.package, hidesText('HNAME'));
  });

  testWidgets('the tables of an annex are shown apart, '
      'each with its name and the graphs of the blank', (tester) async {
    final forms = [
      {
        ...formsJson.first,
        'annexes': [
          {
            'code': 'J0200526',
            'title': 'Додаток 1',
            'tables': [
              {
                'id': '1.1',
                'title': 'Таблиця 1.1. Податкові зобов\'язання за ставкою 20 %',
                'columns': ['T111RXXXXG2', 'T111RXXXXG6'],
              },
              {
                'id': '2.1',
                'title': 'Таблиця 2.1. Податковий кредит за ставкою 20 %',
                'columns': ['T21RXXXXG2', 'T21RXXXXG6'],
              },
            ],
            'fields': [
              {
                'tag': 'T111RXXXXG2',
                'table': '1.1',
                'graph': '2',
                'label': 'ІПН покупця',
              },
              {
                'tag': 'T111RXXXXG6',
                'table': '1.1',
                'graph': '6',
                'label': 'Обсяг постачання',
              },
              {
                'tag': 'T21RXXXXG2',
                'table': '2.1',
                'graph': '2',
                'label': 'ІПН постачальника',
              },
              {
                'tag': 'T21RXXXXG6',
                'table': '2.1',
                'graph': '6',
                'label': 'Обсяг придбання',
              },
            ],
          },
        ],
      },
    ];
    final built = buildJson();
    final files = [...(built['files'] as List)];
    final annex = Map<String, Object?>.of(files[1] as JsonMap);
    annex['data'] = {
      'code': 'J0200526',
      'values': <String, Object?>{},
      'rows': {
        'T111RXXXXG2': {'1': '222222222222'},
        'T111RXXXXG6': {'1': '1000.00'},
        'T21RXXXXG2': {'1': '111111111111'},
        'T21RXXXXG6': {'1': '45000.30'},
      },
    };
    files[1] = annex;
    final rpc = regRpc()
      ..onValue('regforms.form.list', forms)
      ..on('regforms.preview', (p) => {...built, 'files': files});
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('J0200126', '2026-03');
    await page.package.openFile('J0200526', 1);
    expect(
      page.package.tableTitle(0),
      showsText('Таблиця 1.1. Податкові зобов\'язання за ставкою 20 %'),
    );
    expect(
      page.package.tableTitle(1),
      showsText('Таблиця 2.1. Податковий кредит за ставкою 20 %'),
    );
    final screen = app.screen;
    // The first table has only its own rows.
    expect(
      screen.semanticsTextOf('grid:regforms.rows/0/T111RXXXXG2'),
      '222222222222',
    );
    expect(screen.hasId('grid:regforms.rows/0/T21RXXXXG2'), isFalse);
    expect(
      screen.semanticsTextOf('grid:regforms.rows.1.0/0/T21RXXXXG6'),
      matches(RegExp(r'^45\s000,30$')),
    );
    expect(app.screen, showsText('гр. 2 ІПН постачальника\nT21RXXXXG2'));
  });

  testWidgets('errors block the export; the check tab lists them', (
    tester,
  ) async {
    final rpc = regRpc()
      ..on(
        'regforms.preview',
        (_) => buildJson(
          ok: false,
          issues: [
            {
              'severity': 'ERROR',
              'source': 'DATA',
              'form': 'J0200126',
              'field': 'R11GB',
              'line': '1.1',
              'message': 'Поле R11GB: ціле число без копійок',
            },
            {
              'severity': 'WARNING',
              'source': 'CHECK',
              'form': 'J0200126',
              'message': 'ПН № 7 не зареєстровано в ЄРПН',
            },
          ],
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('J0200126', '2026-03');
    expect(app.screen, showsTextContaining('Помилок: 1'));
    expect(
      app.screen,
      showsText('Поле R11GB: ціле число без копійок'),
      reason: 'the check tab opens by itself',
    );
    expect(app.screen, showsTextContaining('рядок 1.1 (R11GB)'));
    expect(page.package.exportButton.isEnabled, isFalse);

    // «Перевірити» checks the text of every file against the XSD.
    rpc.onValue('regforms.validate', {
      'valid': true,
      'violations': <Object?>[],
      'format': <Object?>[],
    });
    await page.package.checkButton.tap();
    expect(rpc.count('regforms.validate'), 2);
    expect(rpc.lastParams('regforms.validate')['xml'], contains('<DECLAR'));
    expect(page.package.checked(fileName), isShown);
  });

  testWidgets('a remark about a card leads to that card', (tester) async {
    const person = '0192f000-0000-7000-8000-0000000000p1';
    final rpc = regRpc()
      ..on(
        'regforms.preview',
        (_) => buildJson(
          ok: false,
          issues: [
            {
              'severity': 'WARNING',
              'source': 'CHECK',
              'form': 'J0200126',
              'message': 'ПН № 7 не зареєстровано в ЄРПН',
            },
            {
              'severity': 'ERROR',
              'source': 'CHECK',
              'form': 'J0200126',
              'code': 'payroll.person_sex_unknown',
              'message':
                  'Стать невідома: у картці фізичної особи «Савчук Ігор '
                  'Петрович» не задано стать',
              'link': {'kind': 'CATALOG', 'type': 'person', 'id': person},
            },
          ],
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    await page.openCell('J0200126', '2026-03');
    expect(
      page.package.issueOpenCard(0),
      isNot(isShown),
      reason: 'a remark without a card has no button',
    );
    await page.package.issueOpenCard(1).tap();
    expect(app.location, AppRoutes.catalogItem('person', person));
  });

  testWidgets('the package and the card show the deadline and to whom', (
    tester,
  ) async {
    final rpc = regRpc()
      ..onValue('regforms.form.list', [
        ...formsJson,
        {
          'code': 'J0901107',
          'title': 'Фінансова звітність малого підприємства',
          'module': 'statements',
          'periodKinds': ['QUARTER', 'HALF_YEAR', 'NINE_MONTHS', 'YEAR'],
          'states': ['ORIGINAL'],
          'annexes': <Object?>[],
          'linked': <Object?>[],
          'deadlineText':
              'Окремо від декларації з прибутку проміжна фінансова '
              'звітність подається органу державної статистики до 30 числа '
              'місяця, що настає за кварталом.',
        },
      ])
      ..on(
        'regforms.preview',
        (_) => {
          ...buildJson(),
          'deadline': '2026-03-30',
          'deadlineNote':
              'Окремо від декларації з прибутку проміжна фінансова '
              'звітність подається органу державної статистики.',
        },
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?period=2026-03&form=J0200126',
    );
    final page = app.harness(RegformsPageHarness.kind);
    expect(
      page.formCard('J0901107').deadline('J0901107').value,
      contains('органу державної статистики до 30 числа'),
    );
    final package = page.package;
    expect(
      package.periodLine.value,
      contains('граничний строк подання — 30.03.2026'),
    );
    expect(
      package.deadlineNote.message,
      contains('органу державної статистики'),
    );
  });

  testWidgets('an already filed period proposes «Звітний новий»', (
    tester,
  ) async {
    final rpc = regRpc()
      ..on(
        'regforms.preview',
        (p) => buildJson(
          state: p['state'] as String,
          previous: submissionJson(period: '2026-03'),
          filedBefore: 'файл $fileName, звітний вивантажено',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?period=2026-03&form=J0200126',
    );
    final package = app.harness(RegformsPageHarness.kind).package;
    expect(package.frame, isShown);
    expect(package.filedNote, isShown);
    await package.chooseState('Звітний новий');
    expect(rpc.lastParams('regforms.preview')['state'], 'NEW');
    expect(package.filedNote, isNotShown);
  });

  testWidgets('a period filed by the mark «подано» alone (no file of the '
      'program) proposes «Звітний новий» too: the server says what is '
      'filed', (tester) async {
    final rpc = regRpc()
      ..on(
        'regforms.preview',
        (p) => buildJson(
          state: p['state'] as String,
          filedBefore: 'позначка «подано» від 18.04.2026',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?period=2026-03&form=J0200126',
    );
    final package = app.harness(RegformsPageHarness.kind).package;
    expect(package.filedNote, isShown);
    expect(
      package.filedNote,
      showsTextContaining('позначка «подано» від 18.04.2026'),
    );
  });

  testWidgets('the address opens the package in the state it names', (
    tester,
  ) async {
    final rpc = regRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?period=2026-03&form=J0200126&state=NEW',
    );
    final package = app.harness(RegformsPageHarness.kind).package;
    expect(package.frame, isShown);
    expect(rpc.lastParams('regforms.preview')['state'], 'NEW');
    // Without the VAT return of the server (an older one) no warning.
    expect(
      app.screen.byKey(NoticeBannerHarness.kind, const Key('vat-filed-banner')),
      isNotShown,
    );
  });

  testWidgets('a window made narrow and wide again keeps the package as the '
      'accountant set it: the state, the parameters, the tab, the year', (
    tester,
  ) async {
    final rpc = regRpc()
      ..onValue('regforms.form.list', [
        formsJson.first,
        {
          ...formsJson.last,
          'params': [
            {'name': 'addendum', 'label': 'Текст доповнення', 'kind': 'STRING'},
          ],
        },
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?year=2025',
      window: const Size(1920, 1080),
    );
    final page = app.harness(RegformsPageHarness.kind);
    await page.filterModule('closing');
    await page.openCell('J0100130', '2025-Y');
    final package = page.package;
    await package.chooseState('Уточнюючий');
    await package.param('addendum').commitText('Виправлено');
    await package.tabs.select('XML');
    expect(rpc.lastParams('regforms.preview')['state'], 'CLARIFYING');

    for (final window in const [
      Size(1280, 700),
      WindowSize.phone,
      Size(1920, 1080),
    ]) {
      tester.view.physicalSize = window;
      await tester.pumpAndSettle();
      final request = rpc.lastParams('regforms.preview');
      expect(request['state'], 'CLARIFYING', reason: '$window');
      expect(request['form'], 'J0100130', reason: '$window');
      expect(request['period'], '2025-Y', reason: '$window');
      expect(package.stateSwitch.selectedLabel, 'Уточнюючий');
      expect(package.param('addendum').text, 'Виправлено', reason: '$window');
      expect(package.tabs.selectedIndex, 2, reason: '$window');
    }
    expect(page.cell('J0100130', '2025-Y'), isShown);
    expect(page.cell('J0200126', '2025-03'), isNotShown);
  });

  testWidgets('a look at the journal and back keeps the kind of the return and '
      'its parameters; another period starts anew', (tester) async {
    final rpc = regRpc()
      ..onValue('regforms.form.list', [
        formsJson.first,
        {
          ...formsJson.last,
          'params': [
            {'name': 'addendum', 'label': 'Текст доповнення', 'kind': 'STRING'},
          ],
        },
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?year=2025',
      window: const Size(1920, 1080),
    );
    final page = app.harness(RegformsPageHarness.kind);
    await page.filterModule('closing');
    await page.openCell('J0100130', '2025-Y');
    final package = page.package;
    await package.chooseState('Уточнюючий');
    await package.param('addendum').commitText('Виправлено');
    await page.view.select('Журнал подань');
    expect(page.journal, isShown);
    await page.view.select('Форми');
    expect(package.stateSwitch.selectedLabel, 'Уточнюючий');
    expect(package.param('addendum').text, 'Виправлено');
    final request = rpc.lastParams('regforms.preview');
    expect(request['state'], 'CLARIFYING');
    expect(request['params'], {'addendum': 'Виправлено'});

    await page.openCell('J0100130', '2025-9M');
    expect(package.stateSwitch.selectedLabel, 'Звітний');
    expect(package.param('addendum').text, '');
  });

  testWidgets('a VAT return changed after filing warns in the panel; '
      '«Звітна нова» switches it to «Звітний новий»', (tester) async {
    final rpc = regRpc()
      ..onValue('vat.declaration.get', {
        'periodLabel': 'березень 2026 року',
        'reportPeriod': '2026-03',
        'filingDeadline': '2026-04-20',
        'paymentDeadline': '2026-04-30',
        'lines': <Object?>[],
        'payable': '0.00',
        'refundable': '0.00',
        'xml': '',
        'filed': {
          'source': 'DECLARATION',
          'fileName': fileName,
          'state': 'ORIGINAL',
          'differs': true,
          'diff': [
            {
              'code': '18',
              'vatBefore': '4477.00',
              'vatAfter': '4977.00',
              'delta': '500.00',
            },
          ],
        },
      })
      ..onValue('vat.correctionPlan.get', {'action': 'NEW'});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?period=2026-03&form=J0200126',
    );
    final package = app.harness(RegformsPageHarness.kind).package;
    final banner = package.vatFiledBanner;
    expect(banner, isShown);
    // 4 977 − 4 477 = +500.
    expect(banner, showsTextContaining('р. 18 +500,00'));
    expect(rpc.lastParams('regforms.preview')['state'], 'ORIGINAL');
    await package.vatNewReturnButton.tap();
    expect(rpc.lastParams('regforms.preview')['state'], 'NEW');
  });

  /// A server whose VAT return of March was filed with different figures.
  FakeRpc filedReturnRpc() => regRpc()
    ..onValue('vat.declaration.get', {
      'periodLabel': 'березень 2026 року',
      'reportPeriod': '2026-03',
      'filingDeadline': '2026-04-20',
      'paymentDeadline': '2026-04-30',
      'lines': <Object?>[],
      'payable': '0.00',
      'refundable': '0.00',
      'xml': '',
      'filed': {
        'source': 'DECLARATION',
        'fileName': fileName,
        'state': 'ORIGINAL',
        'differs': true,
        'diff': [
          {
            'code': '18',
            'vatBefore': '4477.00',
            'vatAfter': '4977.00',
            'delta': '500.00',
          },
        ],
      },
    })
    ..onValue('vat.correctionPlan.get', {'action': 'NEW'});

  testWidgets('the export of the VAT return asks its warning anew (the '
      'panel of vat, regformPanel)', (tester) async {
    final rpc = filedReturnRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?period=2026-03&form=J0200126',
      overrides: [regOutputProvider.overrideWithValue(FakeOutput())],
    );
    final package = app.harness(RegformsPageHarness.kind).package;
    expect(package.vatFiledBanner, isShown);
    final before = rpc.count('vat.declaration.get');
    await package.keys.save();
    expect(rpc.count('regforms.export'), 1);
    expect(rpc.count('vat.declaration.get'), before + 1);
    expect(rpc.lastParams('vat.declaration.get'), {
      'org': orgId,
      'period': '2026-03',
    });
  });

  testWidgets('without the module vat the package of the VAT return has '
      'no warning and asks nothing of vat', (tester) async {
    final rpc = filedReturnRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?period=2026-03&form=J0200126',
      overrides: [regOutputProvider.overrideWithValue(FakeOutput())],
      modules: [
        for (final m in clientModules)
          if (m.code != 'vat') m,
      ],
    );
    final package = app.harness(RegformsPageHarness.kind).package;
    expect(package.frame, isShown);
    expect(package.vatFiledBanner, isNotShown);
    await package.keys.save();
    expect(rpc.count('regforms.export'), 1);
    expect(rpc.count('vat.declaration.get'), 0);
    expect(rpc.count('vat.correctionPlan.get'), 0);
  });

  testWidgets('a numbering error of the export is shown in the panel', (
    tester,
  ) async {
    final rpc = regRpc()
      ..onError(
        'regforms.export',
        const RpcException(
          code: RpcErrorCode.businessRule,
          message:
              'Звітний документ за березень 2026 уже вивантажено: подайте '
              '«звітний новий» до граничного строку або «уточнюючий» після нього',
        ),
      );
    final output = FakeOutput();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?period=2026-03&form=J0200126',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    await app.harness(RegformsPageHarness.kind).package.exportButton.tap();
    expect(app.screen, showsTextContaining('уже вивантажено'));
    expect(output.saved, isEmpty);
  });

  testWidgets('the journal downloads a file again and records a receipt', (
    tester,
  ) async {
    final rpc = regRpc()
      ..onValue('regforms.submission.download', {
        'fileName': fileName,
        'contentType': 'application/xml',
        'size': 2,
        'base64': base64Encode([0xCF, 0xC4]),
      })
      ..on('regforms.submission.setStatus', (_) => <Object?>[]);
    final output = FakeOutput();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms?view=journal',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    final journal = app.harness(RegformsPageHarness.kind).journal;
    expect(journal.list, isShown);
    const id = '0192f000-0000-7000-8000-00000000aa01';
    await journal.downloadButton(id).tap();
    expect(rpc.lastParams('regforms.submission.download'), {'id': id});
    expect(output.saved.single.$2, [0xCF, 0xC4], reason: 'byte for byte');

    // The menu opened by a click is walked by the keyboard: ↓ to
    // «Прийнято», ↓ to «Не прийнято», Enter.
    final menu = await journal.openStatusMenu(id);
    expect(app.screen.arrowMenu.hasFocusInside, isTrue);
    await menu.keys.arrowDown();
    await menu.keys.arrowDown();
    await menu.keys.enter();
    final dialog = journal.statusDialog;
    await dialog.note.enterText('Квитанція № 2: помилка');
    await dialog.okButton.tap();
    expect(rpc.lastParams('regforms.submission.setStatus'), {
      'id': id,
      'status': 'REJECTED',
      'note': 'Квитанція № 2: помилка',
    });
  });

  testWidgets('«Перевірити файл…» checks a file of any program', (
    tester,
  ) async {
    final rpc = regRpc()
      ..onValue('regforms.validate', {
        'valid': false,
        'form': 'J0200126',
        'title': 'Декларація з ПДВ',
        'violations': [
          {
            'kind': 'TYPE',
            'path': 'DECLAR/DECLARBODY/R11GB',
            'field': 'R11GB',
            'message': 'ціле число без копійок',
          },
        ],
        'format': [
          {
            'code': 'encoding',
            'message':
                'Файл починається з BOM: для ДПС потрібне кодування '
                'windows-1251 без BOM',
          },
        ],
      });
    final output = FakeOutput()
      ..toPick = PickedFile('decl.xml', Uint8List.fromList([0x3C, 0x41]));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    await app.harness(RegformsPageHarness.kind).checkFileButton.tap();
    expect(rpc.lastParams('regforms.validate'), {
      'base64': base64Encode([0x3C, 0x41]),
      'fileName': 'decl.xml',
    });
    expect(app.screen, showsText('Файл має помилки'));
    expect(app.screen, showsText('R11GB: ціле число без копійок'));
    expect(app.screen, showsTextContaining('BOM'));
    final RegValidationDialogHarness dialog = app
        .harness(RegformsPageHarness.kind)
        .validationDialog;
    expect(dialog.title, 'Файл має помилки');
    expect(dialog, showsText('Файл: decl.xml'));
    expect(dialog, showsText('Форма: J0200126 — Декларація з ПДВ'));
    // The file format problems come first, then the schema problems.
    expect(dialog.problems, [
      'Файл починається з BOM: для ДПС потрібне кодування '
          'windows-1251 без BOM',
      'R11GB: ціле число без копійок',
    ]);
  });

  testWidgets('«Перевірити файл…» names Держстат for a statistical form', (
    tester,
  ) async {
    final rpc = regRpc()
      ..onValue('regforms.validate', {
        'valid': true,
        'form': 'S0301016',
        'title': 'Звіт із праці (№ 1-ПВ, місячна)',
        'violations': <Object?>[],
        'format': <Object?>[],
      });
    final output = FakeOutput()
      ..toPick = PickedFile(
        '800070012345678S030101610000001102026.xml',
        Uint8List.fromList([0x3C, 0x41]),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      overrides: [regOutputProvider.overrideWithValue(output)],
    );
    await app.harness(RegformsPageHarness.kind).checkFileButton.tap();
    final RegValidationDialogHarness dialog = app
        .harness(RegformsPageHarness.kind)
        .validationDialog;
    expect(dialog.title, 'Файл відповідає схемі Держстату');
    expect(dialog, showsTextContaining('видає Держстат після подання'));
  });

  testWidgets('a per-document form is built from a chosen document', (
    tester,
  ) async {
    const tnId = '0192f000-0000-7000-8000-00000000bb01';
    final rpc = regRpc()
      ..onValue('regforms.form.list', [
        {
          'code': 'J1201016',
          'title': 'Податкова накладна',
          'module': 'vat',
          'norm': 'наказ МФУ від 31.12.2015 № 1307',
          'periodKinds': ['MONTH'],
          'perDocument': 'vat.tax_invoice',
          'states': ['ORIGINAL'],
          'annexes': <Object?>[],
          'linked': <Object?>[],
        },
      ])
      ..onValue(
        'doc.list',
        page([
          {
            'id': tnId,
            'type': 'vat.tax_invoice',
            'typeLabel': 'Податкова накладна',
            'number': 'ПН-000015',
            'date': '2026-10-15',
            'status': 'POSTED',
            'deletionMark': false,
            'total': '2040.00',
            'counterparty': 'ТОВ «Альфа»',
          },
        ]),
      );
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final reg = app.harness(RegformsPageHarness.kind);
    await reg.pickDocumentButton('J1201016').tap();
    expect(rpc.lastParams('doc.list')['types'], ['vat.tax_invoice']);
    expect(rpc.lastParams('doc.list')['status'], 'POSTED');
    await reg.documentPicker.choose(tnId);
    expect(rpc.lastParams('regforms.preview'), {
      'org': orgId,
      'form': 'J1201016',
      'period': '2026-10',
      'state': 'ORIGINAL',
      'document': tnId,
    });
    expect(app.screen, showsTextContaining('ПН-000015', times: null));
  });

  testWidgets(
    'a ФОП-роботодавець: no tiles of J0500111 «не подано» for every month — the card of the quarterly F0500111',
    (tester) async {
      final rpc = regRpc()
        ..onValue('regforms.form.list', [
          ...formsJson,
          {
            'code': 'J0500111',
            'title': 'Податковий розрахунок',
            'module': 'payroll',
            // The server: the J-form is not the ФОП's.
            'visible': false,
            'hiddenReason': 'Форма для юридичної особи, а організація — ФОП',
            'periodKinds': ['MONTH'],
            'states': ['ORIGINAL'],
            'annexes': <Object?>[],
            'linked': <Object?>[],
          },
          {
            'code': 'F0500111',
            'title': 'Податковий розрахунок (ФОП, щокварталу)',
            'module': 'payroll',
            'periodKinds': ['QUARTER'],
            'states': ['ORIGINAL'],
            'annexes': <Object?>[],
            'linked': <Object?>[],
          },
        ])
        ..on(
          'catalog.list',
          (p) => p['type'] == 'organization'
              ? page([
                  {
                    'id': org2Id,
                    'code': '0002',
                    'name': 'ФОП Тестова О. І.',
                    'isGroup': false,
                    'deletionMark': false,
                    'data': {
                      'kind': 'FOP',
                      'edrpou': '1234567890',
                      'taxSystem': 'SINGLE_3',
                      'vatPayer': false,
                      'hasEmployees': true,
                    },
                  },
                ])
              : page(const []),
        );
      final app = await pumpApp(
        tester,
        rpc,
        location: '/regforms',
        store: const {'session.organization': org2Id},
      );
      final reg = app.harness(RegformsPageHarness.kind);
      expect(reg.formCard('J05001'), isNotShown);
      expect(reg.formCard('J0500111'), isNotShown);
      expect(reg.formCard('F0500111'), isShown);
    },
  );

  testWidgets('a ФОП who is no VAT payer today sees the VAT return of the '
      'year in which he was one: the server decides by the status of the '
      'reporting period', (tester) async {
    JsonMap vatForm(int year, bool payer) => {
      'code': 'F0200126',
      'title': 'Податкова декларація з податку на додану вартість',
      'module': 'vat',
      'visible': payer,
      if (!payer)
        'hiddenReason': 'Організація не є платником ПДВ (ст. 180, 183 ПКУ)',
      'periodKinds': ['MONTH'],
      'states': ['ORIGINAL'],
      'annexes': <Object?>[],
      'linked': <Object?>[],
      'taxStatus': [
        for (final m in ['11', '12'])
          {
            'period': '$year-$m',
            'statuses': [
              {'taxSystem': 'SINGLE_3', 'vatPayer': payer},
            ],
          },
      ],
    };
    // A VAT payer in 2026 but not in 2025: the server reports the status of
    // every period of the requested year.
    final rpc = regRpc()
      ..on('regforms.form.list', (p) {
        final year = p['year'] as int;
        return [vatForm(year, year == 2026)];
      })
      ..on(
        'catalog.list',
        (p) => p['type'] == 'organization'
            ? page([
                {
                  'id': org2Id,
                  'code': '0002',
                  'name': 'ФОП Тестова О. І.',
                  'isGroup': false,
                  'deletionMark': false,
                  // Today the organization is in the 3rd group and is no longer
                  // a VAT payer.
                  'data': {
                    'kind': 'FOP',
                    'edrpou': '1234567890',
                    'taxSystem': 'SINGLE_3',
                    'vatPayer': false,
                    'hasEmployees': false,
                  },
                },
              ])
            : page(const []),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      store: const {'session.organization': org2Id},
    );
    final reg = app.harness(RegformsPageHarness.kind);
    // The list is requested with the organization and the year of the screen.
    expect(rpc.lastParams('regforms.form.list'), {'org': org2Id, 'year': 2026});
    expect(reg.formCard('F0200126'), isShown);
    // A year in which the ФОП is no VAT payer in any period: no VAT return.
    await reg.previousYear();
    expect(rpc.lastParams('regforms.form.list'), {'org': org2Id, 'year': 2025});
    expect(reg.formCard('F0200126'), isNotShown);
  });

  testWidgets('«Показати всі розділи» shows a form the organization does not '
      'file, with the reason the server gives', (tester) async {
    final rpc = regRpc()
      ..onValue('regforms.form.list', [
        ...formsJson,
        {
          'code': 'J0500111',
          'title': 'Податковий розрахунок',
          'module': 'payroll',
          'area': 'payroll',
          'areaLabel': 'Зарплата і ЄСВ',
          'visible': false,
          'hiddenReason':
              'Організація не має найманих працівників (профіль організації)',
          'periodKinds': ['MONTH'],
          'states': ['ORIGINAL'],
          'annexes': <Object?>[],
          'linked': <Object?>[],
        },
      ]);
    var app = await pumpApp(tester, rpc, location: '/regforms');
    var reg = app.harness(RegformsPageHarness.kind);
    expect(reg.formCard('J0500111'), isNotShown);
    expect(reg.moduleTab('payroll'), isNotShown);
    expect(reg.formCard('J0200126'), isShown);
    app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      store: const {'session.period': '2026-03', 'ui.showAllSections': 'true'},
    );
    reg = app.harness(RegformsPageHarness.kind);
    expect(
      reg.formCard('J0500111'),
      showsTextContaining('Не для цієї організації: Організація не має'),
    );
    expect(reg.moduleTab('payroll'), showsText('Зарплата і ЄСВ'));
    expect(reg.formCard('J0200126'), hidesText('Не для цієї організації'));
  });

  testWidgets(
    'a period before the start of accounting: «до початку обліку», not «не подано»',
    (tester) async {
      final rpc = regRpc()
        ..onValue('regforms.form.list', [
          {
            'code': 'J0200126',
            'title': 'Податкова декларація з податку на додану вартість',
            'module': 'vat',
            'periodKinds': ['MONTH'],
            'states': ['ORIGINAL'],
            'annexes': <Object?>[],
            'linked': <Object?>[],
            'taxStatus': [
              for (final m in ['10', '11'])
                {
                  'period': '2026-$m',
                  'statuses': [
                    {'taxSystem': 'GENERAL', 'vatPayer': true},
                  ],
                  // The server: October ends before the start.
                  if (m == '10') 'beforeStart': true,
                  'filing': m == '10'
                      ? filingJson(
                          '2026-$m',
                          'BEFORE_START',
                          'до початку обліку',
                        )
                      : filingJson('2026-$m', 'NOT_FILED', 'не подано'),
                },
            ],
          },
        ]);
      final app = await pumpApp(tester, rpc, location: '/regforms');
      final reg = app.harness(RegformsPageHarness.kind);
      expect(
        reg.cell('J0200126', '2026-10'),
        showsTextContaining('до початку'),
      );
      expect(reg.cell('J0200126', '2026-11'), showsTextContaining('не подано'));
    },
  );

  testWidgets('without forms on the server the screen explains it', (
    tester,
  ) async {
    final rpc = standardRpc();
    final app = await pumpApp(tester, rpc, location: '/regforms');
    expect(
      app.screen,
      showsTextContaining('ще немає форм регламентованої звітності'),
    );
  });

  test('periods: wire forms, labels and order', () {
    expect(RegPeriod.tryParse('2026-10')!.label, 'жовтень 2026');
    expect(RegPeriod.tryParse('2026-Q3')!.label, 'III квартал 2026');
    expect(RegPeriod.tryParse('2026-H1')!.wire, '2026-H1');
    expect(RegPeriod.tryParse('2026')!.wire, '2026-Y');
    expect(RegPeriod.tryParse('2026-9M')!.lastDay, '2026-09-30');
    expect(RegPeriod.tryParse('2026-Q1')!.firstDay, '2026-01-01');
    expect(RegPeriod.tryParse('2026-13'), isNull);
    expect(RegPeriod.tryParse('2026-Q5'), isNull);
    expect(
      [
        for (final p in periodsOfYear(2026, [
          RegformPeriodKind.year,
          RegformPeriodKind.quarter,
          RegformPeriodKind.halfYear,
          RegformPeriodKind.nineMonths,
        ]))
          p.wire,
      ],
      // A cumulative form: II–IV quarters are the half-year, 9 months and the
      // year.
      ['2026-Q1', '2026-H1', '2026-9M', '2026-Y'],
    );
    expect(
      [
        for (final p in periodsOfYear(2026, [RegformPeriodKind.quarter]))
          p.wire,
      ],
      ['2026-Q1', '2026-Q2', '2026-Q3', '2026-Q4'],
    );
    final form = RegForm.fromJson(asJsonMap(formsJson.first));
    expect(form.periodsOf(2024).map((p) => p.wire), [
      '2024-10',
      '2024-11',
      '2024-12',
    ], reason: 'valid from October 2024');
  });

  test('values read like the paper form', () {
    expect(regValueText('1200.50'), '1${' '}200,50');
    expect(regValueText('111111111111'), '111111111111');
    expect(regValueText('2026-10-15'), '15.10.2026');
    expect(regValueText(true), 'Х');
    expect(regValueText(false), '');
    // The КВЕД is a code, not the sum 62,01.
    expect(regValueText('62.01', tag: 'HKVED'), '62.01');
    expect(regValueText('62.01', tag: 'R0101G3'), '62,01');
  });

  // The classifier-of-professions code in Д5 (графа 14, text in the XSD) is not
  // the sum 2 132,20; the annex columns take their names from the columns of
  // the form, not from the tags.
  test(
    'a code typed as text stays as it is; annex columns name the graphs',
    () {
      expect(
        regValueText(
          '2132.2',
          tag: 'T1RXXXXG14S',
          type: RegformFieldTypeKind.text,
        ),
        '2132.2',
      );
      expect(regValueText('62.01', type: RegformFieldTypeKind.text), '62.01');
      expect(regValueText('0110', type: RegformFieldTypeKind.integer), '0110');
      expect(
        regValueText('1200.50', type: RegformFieldTypeKind.kop),
        regValueText('1200.50'),
      );
      expect(
        regValueText('2026-11-16', type: RegformFieldTypeKind.date),
        '16.11.2026',
      );
      final form = RegForm.fromJson({
        'code': 'J0500111',
        'title': 'Податковий розрахунок',
        'periodKinds': ['MONTH'],
        'states': ['ORIGINAL'],
        'annexes': [
          {
            'code': 'J0510511',
            'title': 'Додаток Д5',
            'fields': [
              {
                'tag': 'T1RXXXXG13S',
                'line': 'гр. 13',
                'label': 'Професійна назва роботи',
              },
              {
                'tag': 'T1RXXXXG14S',
                'line': 'гр. 14',
                'label': 'Код класифікатора професій',
              },
            ],
          },
        ],
        'linked': <Object?>[],
      });
      expect(
        regColumnTitle([form], 'J0510511', 'T1RXXXXG14S'),
        'гр. 14 Код класифікатора професій',
      );
      expect(regColumnTitle([form], 'J0510511', 'T1RXXXXG15S'), 'T1RXXXXG15S');
      expect(
        regOrdered(
          [form],
          'J0510511',
          ['T1RXXXXG15S', 'T1RXXXXG14S', 'T1RXXXXG13S'],
        ),
        ['T1RXXXXG13S', 'T1RXXXXG14S', 'T1RXXXXG15S'],
      );
      final build = RegBuild.fromJson({
        'form': 'J0500111',
        'title': 'Податковий розрахунок',
        'period': '2026-11',
        'periodLabel': 'листопад 2026',
        'state': 'ORIGINAL',
        'ok': true,
        'files': [
          {
            'form': 'J0510511',
            'title': 'Додаток Д5',
            'role': 'ANNEX',
            'fileName': 'J0510511.XML',
            'xml': '',
            'data': {
              'code': 'J0510511',
              'values': <String, Object?>{},
              'rows': {
                'T1RXXXXG14S': {'1': '2132.2'},
              },
            },
            'fieldTypes': {
              'T1RXXXXG14S': {'kind': 'TEXT'},
            },
          },
        ],
        'issues': <Object?>[],
      });
      expect(build.files.single.fieldTypes, {
        'T1RXXXXG14S': RegformFieldTypeKind.text,
      });
      final html = regPackageHtml(
        build: build,
        forms: [form],
        generatedAt: DateTime(2026, 11, 13),
      );
      expect(html, contains('гр. 14 Код класифікатора професій'));
      expect(html, contains('>2132.2<'));
      expect(html, isNot(contains('132,20')));
    },
  );

  // Editions of one report (the same C_DOC and C_DOC_SUB, that is the first six
  // characters, as in `registry::version_for` on the server) share one card,
  // and each period opens the edition valid for it. Otherwise the payroll
  // return of 2026 would have two cards: J0500110 for 01–06 and J0500111 from
  // 07.
  testWidgets('editions of one report share a card, the period picks one', (
    tester,
  ) async {
    JsonMap edition(String code, {String? from, String? to}) => {
      'code': code,
      'title':
          'Податковий розрахунок сум доходу, нарахованого (сплаченого) на '
          'користь платників податку',
      'module': 'payroll',
      'norm': 'наказ Мінфіну від 13.01.2015 № 4',
      'periodKinds': ['MONTH'],
      'validFrom': ?from,
      'validTo': ?to,
      'states': ['ORIGINAL', 'NEW'],
      'annexes': <Object?>[],
      'linked': <Object?>[],
    };
    final rpc = regRpc(journal: const [])
      ..onValue('regforms.form.list', [
        ...formsJson,
        edition('J0500110', from: '2025-01', to: '2026-06'),
        edition('J0500111', from: '2026-07'),
      ]);
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);

    expect(page.formCard('J05001'), isShown);
    expect(page.formCard('J0500110'), isNotShown);
    expect(page.formCard('J0500111'), isNotShown);
    final card = page.formCard('J05001');
    expect(card.cell('J0500110', '2026-06'), isShown);
    expect(card.cell('J0500111', '2026-07'), isShown);
    expect(card.cell('J0500110', '2026-07'), isNotShown);
    expect(card.cell('J0500111', '2026-06'), isNotShown);
    // Both editions are named with their months.
    expect(card, showsTextContaining('J0500110 — 01.2025–06.2026'));
    expect(card, showsTextContaining('J0500111 — з 07.2026'));

    await card.cell('J0500111', '2026-07').ensureVisible();
    await card.cell('J0500111', '2026-07').tap();
    expect(rpc.lastParams('regforms.preview')['form'], 'J0500111');
    await card.cell('J0500110', '2026-06').ensureVisible();
    await card.cell('J0500110', '2026-06').tap();
    expect(rpc.lastParams('regforms.preview')['form'], 'J0500110');

    // A year with one edition shows the same card with only that edition.
    await page.previousYear();
    expect(card.cell('J0500110', '2025-12'), isShown);
    expect(card, hidesTextContaining('J0500111'));
  });

  // A row of the list: the title over its codes at any width. Codes beside the
  // title would squeeze it into a column of one word per line on a phone.
  for (final (name, window) in const [
    ('a phone', WindowSize.phone),
    ('a phone held landscape', WindowSize.phoneLandscape),
    ('a laptop', Size(1280, 700)),
  ]) {
    testWidgets('$name: the codes of a report stand under its title, from the '
        'same edge', (tester) async {
      final app = await pumpApp(
        tester,
        regRpc(),
        location: '/regforms',
        window: window,
      );
      final card = app.harness(RegformsPageHarness.kind).formCard('J0200126');
      final title = card.textRect(
        'Податкова декларація з податку на додану вартість',
      );
      final codes = card.textRect('J0200126');
      expect(title.bottom, lessThanOrEqualTo(codes.top));
      expect(title.left, codes.left);
      expect(title.width, greaterThan(card.size.width / 4));
    });
  }

  // Otherwise on 844×390, a phone held in landscape, the header, the state, the
  // actions and the summary of the package would take the whole height and
  // leave none for the figures.
  testWidgets('on a phone held landscape the package scrolls as one: the '
      'figures follow its header and keep their rows', (tester) async {
    final rpc = regRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/regforms',
      window: WindowSize.phoneLandscape,
      overrides: [regOutputProvider.overrideWithValue(FakeOutput())],
    );
    final page = app.harness(RegformsPageHarness.kind);
    await page.cell('J0200126', '2026-03').ensureVisible();
    await page.openCell('J0200126', '2026-03');
    final values = page.package.values;
    expect(values, isShown);
    expect(values.size.height, greaterThan(3 * DsSize.gridRow));
    await values.ensureVisible();
    expect(values, showsText('ПДВ за основною ставкою'));
    // After scrolling to it, the top of the figures is on the screen.
    expect(values.rect.top, lessThan(WindowSize.phoneLandscape.height));
    expect(values.rect.top, greaterThanOrEqualTo(0));
    // The keys of the package work as on a desktop.
    await page.keys.save();
    expect(rpc.count('regforms.export'), 1);
  });
}
