// Semantics identifiers: the locators shared by widget tests,
// `integration_test` on a real build and Playwright on the web. On the real
// screens (a document form, a journal, a catalog card, a report, a dialog)
// every identifier follows the scheme, is unique within its screen and leads to
// the component it names; every design-system component that takes a key or an
// id sets its identifier.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/features/documents/document_slots.dart';
import 'package:oblik/modules.dart';

import '../core/ui/ds/gallery_harness.dart';
import '../harness_core/harness.dart';
import '../support/dialog_host.dart';
import '../support/fake_rpc.dart';
import '../support/fixtures.dart';
import '../support/fixtures_workspace.dart';
import '../support/test_app.dart';
import 'source_scanner.dart' as scan;

/// The identifier scheme, one pattern per kind.
final _scheme = <String, RegExp>{
  'field': RegExp(r'^field:[A-Za-z][A-Za-z0-9_]*$'),
  'table': RegExp(
    r'^table:[A-Za-z][A-Za-z0-9_]*(/\d+/field:[A-Za-z][A-Za-z0-9_]*)?$',
  ),
  // A table, its row at a display position, the cell of a named column; the
  // totals line of a report, the labels of its columns.
  'grid': RegExp(
    r'^grid:[A-Za-z0-9][A-Za-z0-9_.\-]*'
    r'(/(\d+|totals|header)(/[A-Za-z0-9_][A-Za-z0-9_.\-$]*)?)?$',
  ),
  'action': RegExp(r'^action:[A-Za-z0-9][A-Za-z0-9_.\-]*$'),
  'dialog': RegExp(r'^dialog:(card:)?[A-Za-z0-9][A-Za-z0-9_.\-]*$'),
  'page': RegExp(r'^page:/[A-Za-z0-9_/:\-]*$'),
  'section': RegExp(r'^section:[a-z][a-z0-9_]*$'),
  // A page of a section; a part of an explanation card: a value of the formula,
  // a nested explanation, a reason, a norm, a policy clause.
  'item': RegExp(
    r'^item:((document|catalog|report|help|processor):'
    r'|(operand|child|reason|norm|policy)-)[A-Za-z0-9_.\-]+$',
  ),
  // A «Створити» card or a «Потребує уваги» tile of a section's workplace, by
  // the code of the action or of the signal.
  'tile': RegExp(r'^tile:(create|signal)\.[A-Za-z0-9][A-Za-z0-9_.\-]*$'),
  'tab': RegExp(r'^tab:[A-Za-z0-9][A-Za-z0-9_.\-]*$'),
  'status': RegExp(r'^status:[A-Za-z0-9][A-Za-z0-9_.\-]*$'),
  // An option of a list or of a radio group, by its value.
  'option': RegExp(r'^option:\S+$'),
};

/// The identifiers of [ids] that break the scheme.
List<String> _offScheme(Iterable<String> ids) => [
  for (final id in ids)
    if (!(_scheme[id.split(':').first]?.hasMatch(id) ?? false)) id,
];

/// The identifiers that occur more than once.
List<String> _repeated(List<String> ids) {
  final seen = <String>{};
  return [
    for (final id in ids)
      if (!seen.add(id)) id,
  ];
}

/// All the checks of one screen: the scheme, uniqueness, and that `field:x` is
/// the field `x` and `action:x` a button.
void _expectWellFormed(Harness screen, {required String where}) {
  final ids = screen.semanticsIds;
  expect(ids, isNotEmpty, reason: where);
  expect(_offScheme(ids), isEmpty, reason: '$where: off the scheme');
  expect(_repeated(ids), isEmpty, reason: '$where: not unique');
  for (final id in ids) {
    if (id.startsWith('field:')) {
      final name = id.substring('field:'.length);
      expect(screen.field(name).name, name, reason: '$where: $id');
    }
    if (id.startsWith('action:')) {
      expect(
        screen.byId(ButtonHarness.kind, id).exists,
        isTrue,
        reason: '$where: $id is not a button',
      );
    }
  }
}

/// A module that fills the explanations slot with an opener that does nothing:
/// the form offers its «?» and Shift+F1 just as with the module of another
/// edition.
final _openerProbe = ClientModule(
  'explanations_probe',
  label: 'Перевірка слоту пояснень',
  contributes: [
    explanationOpener.add(
      ExplanationOpener(
        label: 'Пояснення',
        afterSave: 'Пояснення — після запису',
        open: (_, _) async {},
      ),
    ),
  ],
);

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('doc.list', page([invoiceJson()]))
  ..onValue('doc.movements.get', movementsJson)
  ..on('catalog.get', (p) => counterparties.first);

void main() {
  group('real screens', () {
    testWidgets('a document form', (tester) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      unawaited(app.router.push<Object?>('/documents/$invoiceId'));
      await app.screen.settle();
      final ids = app.screen.semanticsIds;
      expect(ids, contains('page:/documents/:id'));
      expect(ids, containsAll(['field:counterparty', 'field:warehouse']));
      expect(ids, contains('section:main'));
      // The totals strip and its figures.
      expect(ids, containsAll(['status:totals', 'status:totals.total']));
      _expectWellFormed(app.screen, where: 'форма документа');
    });

    testWidgets('the workplace of a section', (tester) async {
      final rpc = _rpc();
      fakeWorkspace(rpc);
      fakeSignals(rpc, {
        'engine.unposted_documents': signalView('engine.unposted_documents', 2),
      });
      final app = await pumpApp(tester, rpc, location: '/section/sales');
      final ids = app.screen.semanticsIds;
      expect(
        ids,
        containsAll([
          'tile:create.trade.sales_invoice',
          'tile:signal.engine.unposted_documents',
          'grid:section.recent',
          'action:ws-index-toggle',
        ]),
      );
      _expectWellFormed(app.screen, where: 'робоче місце розділу');
      await app.shell.openSectionIndex();
      expect(
        app.screen.semanticsIds,
        contains('item:document:trade.sales_invoice'),
      );
      _expectWellFormed(app.screen, where: 'перелік «Усе в розділі»');
    });

    testWidgets('a journal', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents?type=trade.sales_invoice',
      );
      final ids = app.screen.semanticsIds;
      expect(ids, contains('page:/documents'));
      expect(ids.where((id) => id.startsWith('grid:journal.')), isNotEmpty);
      // The rows: `grid:<id>/<position>`.
      expect(
        ids.any((id) => RegExp(r'^grid:journal\..*/0$').hasMatch(id)),
        isTrue,
      );
      _expectWellFormed(app.screen, where: 'журнал');
    });

    testWidgets('a document form with the marks of explanations', (
      tester,
    ) async {
      final doc = invoiceJson(status: 'POSTED');
      doc['fieldStates'] = {
        'counterparty': {'explained': true},
        'goods/*/amount': {'explained': true},
      };
      final rpc = _rpc()
        ..onValue('doc.get', doc)
        ..onValue('doc.movements.get', {
          ...movementsJson,
          'gl': [
            for (final (i, g) in (movementsJson['gl']! as List).indexed)
              {
                ...(g as Map<String, Object?>),
                if (i == 0) 'explains': 'total:total',
              },
          ],
        });
      // The card is a module of another edition (its package checks the card):
      // here a module that only contributes the opener.
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/$invoiceId',
        modules: [...clientModules, _openerProbe],
      );
      final goods = app.documentForm.table('goods');
      await goods.select(0, 'amount');
      expect(
        app.screen.semanticsIds,
        containsAll(['action:explain', 'action:explain-counterparty']),
      );
      await app.documentForm.panels.glTable.focus();
      expect(app.screen.semanticsIds, contains('action:explain-entry'));
      _expectWellFormed(app.screen, where: 'форма з позначками пояснень');
    });

    testWidgets('a catalog card', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/catalogs/counterparty/$alphaId',
      );
      final ids = app.screen.semanticsIds;
      expect(ids, contains('page:/catalogs/:type/:id'));
      expect(ids, contains('field:edrpou'));
      _expectWellFormed(app.screen, where: 'картка довідника');
    });

    testWidgets('a report', (tester) async {
      final rpc = _rpc()..onValue('report.run', trialBalanceResult);
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/trial_balance',
      );
      await app.report.run();
      final ids = app.screen.semanticsIds;
      expect(ids, contains('page:/reports/:code'));
      expect(ids, containsAll(['field:from', 'field:to']));
      // The table: a number is read by the address of its row and column.
      expect(
        ids,
        containsAll([
          'grid:report',
          'grid:report/header/account',
          'grid:report/header/closeDr',
          'grid:report/0',
          'grid:report/0/account',
          'grid:report/1/closeDr',
          'grid:report/totals',
          'grid:report/totals/turnDr',
          'action:page-back',
          'action:report-params-toggle',
          'action:report-expand-all',
          'action:report-collapse-all',
          'action:report-variants',
        ]),
      );
      String cell(Object row, String column) =>
          app.screen.semanticsTextOf('grid:report/$row/$column');
      expect(cell(0, 'account'), '28');
      expect(cell(1, 'account'), '281');
      expect(cell(1, 'closeDr'), Fmt.amount('1200.00'));
      expect(cell(2, 'account'), '361');
      expect(cell(2, 'turnDr'), Fmt.amount('1440.00'));
      expect(cell('totals', 'turnDr'), isNotEmpty);
      expect(cell('header', 'account'), isNotEmpty);
      _expectWellFormed(app.screen, where: 'звіт');
    });

    testWidgets('a dialog over a form: unique within the dialog', (
      tester,
    ) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      unawaited(app.router.push<Object?>('/documents/$invoiceId'));
      await app.screen.settle();
      await app.documentForm.comment.enterText('Уточнити ціну');
      await app.shell.openSection('main');
      final dialog = app.screen.dialogWithId('unsaved');
      expect(dialog.title, 'Закрити документ?');
      expect(
        dialog.semanticsIds,
        containsAll([
          'dialog:unsaved',
          'action:dismiss',
          'action:doc-leave-discard',
          'action:doc-leave-save',
        ]),
      );
      _expectWellFormed(dialog, where: 'діалог');
      await dialog.dismiss();
      expect(app.screen.hasId('dialog:unsaved'), isFalse);
    });
  });

  group('design-system components put their identifiers', () {
    testWidgets('a table: `grid:<id>` from sortPrefsId or semanticsId', (
      tester,
    ) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 600,
          height: 300,
          child: Row(
            children: [
              for (final id in ['a', 'b', 'c'])
                Expanded(
                  child: DenseTable<String>(
                    columns: [
                      GridColumn(id: 'name', label: 'Назва', value: (r) => r),
                    ],
                    rows: const ['Перший', 'Другий'],
                    semanticsId: id == 'b' ? 'own' : null,
                    sortPrefsId: id == 'a' ? 'journal.x' : null,
                  ),
                ),
            ],
          ),
        ),
      );
      expect(
        screen.semanticsIds.where((id) => id.startsWith('grid:')).toList(),
        // Every column has its id, so the cells are addressed too.
        [
          'grid:journal.x',
          'grid:journal.x/0',
          'grid:journal.x/0/name',
          'grid:journal.x/1',
          'grid:journal.x/1/name',
          'grid:own',
          'grid:own/0',
          'grid:own/0/name',
          'grid:own/1',
          'grid:own/1/name',
        ],
      );
      expect(screen.grid('own').rowCount, 2);
    });

    testWidgets('tabs and statuses with a text key', (tester) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 800,
          height: 200,
          child: Column(
            children: [
              const StatusBadge(
                key: Key('doc-state'),
                tone: StatusTone.success,
                icon: DsIcons.tick,
                label: 'Проведено',
              ),
              const StatusPill(
                key: Key('erpn'),
                tone: StatusTone.info,
                label: 'Зареєстровано',
              ),
              const StatusPill(tone: StatusTone.info, label: 'Без ключа'),
              Expanded(
                child: SectionTabs(
                  tabs: const [
                    AppTab('Товари', key: Key('tab-goods')),
                    AppTab('Послуги'),
                  ],
                  children: const [SizedBox(), SizedBox()],
                ),
              ),
            ],
          ),
        ),
      );
      expect(screen.semanticsIds, [
        'status:doc-state',
        'status:erpn',
        'tab:tab-goods',
      ]);
    });

    testWidgets('standard dialogs: `dialog:<id>` and their buttons', (
      tester,
    ) async {
      await openDialog<bool>(
        tester,
        (context) => showConfirmDialog(
          context,
          title: 'Провести?',
          message: 'Документ буде проведено.',
          confirmLabel: 'Провести',
        ),
      );
      final screen = ScreenHarness(tester);
      final dialog = screen.dialogWithId('confirm');
      expect(dialog.title, 'Провести?');
      expect(dialog.semanticsIds, [
        'dialog:confirm',
        'action:dismiss',
        'action:confirm-ok',
      ]);
      expect(dialog.dismissButton.label, 'Скасувати');
      await dialog.dismiss();
      expect(screen.hasId('dialog:confirm'), isFalse);
    });

    testWidgets('a dialog with a text key is `dialog:<key>`; its buttons '
        'built in place are `action:<key>`', (tester) async {
      await openDialog<bool>(
        tester,
        (context) => showAppDialog<bool>(
          context,
          builder: (context) => AppDialog(
            key: const Key('close-month-dialog'),
            title: 'Закриття місяця',
            actions: [
              TextButton(
                key: const Key('close-month-preview'),
                onPressed: () {},
                child: const Text('Переглянути'),
              ),
            ],
            primary: DialogPrimary.button(
              key: const Key('close-month-confirm'),
              autofocus: true,
              onPressed: () => Navigator.of(context).pop(true),
              label: const Text('Закрити місяць'),
            ),
            child: const Text('Буде виконано регламентні операції.'),
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      final dialog = screen.dialogWithId('close-month-dialog');
      expect(dialog.title, 'Закриття місяця');
      expect(dialog.semanticsIds, [
        'dialog:close-month-dialog',
        'action:dismiss',
        'action:close-month-preview',
        'action:close-month-confirm',
      ]);
      _expectWellFormed(dialog, where: 'діалог з ключем');
      await dialog.button(const Key('close-month-confirm')).tap();
      expect(screen.hasId('dialog:close-month-dialog'), isFalse);
    });

    testWidgets('the variants of an open list and of a radio group: '
        '`option:<value>`', (tester) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 400,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              DsDropdownField<String>(
                label: 'Оцінка запасів',
                value: 'FIFO',
                items: const [
                  DropdownMenuItem(value: null, child: Text('—')),
                  DropdownMenuItem(value: 'FIFO', child: Text('ФІФО')),
                  DropdownMenuItem(
                    value: 'AVERAGE',
                    child: Text('Середньозважена'),
                  ),
                ],
                onChanged: (_) {},
              ),
              DsRadioGroup<int>(
                value: 3,
                options: const [
                  DsRadioOption(2, 'Друга група'),
                  DsRadioOption(3, 'Третя група'),
                ],
                onChanged: (_) {},
              ),
            ],
          ),
        ),
      );
      expect(screen.semanticsIds, ['option:2', 'option:3']);
      final list = screen.first(DsDropdownHarness.kind);
      await list.open();
      // The open list is in the overlay of its field.
      expect(screen.semanticsIds, [
        'option:null',
        'option:FIFO',
        'option:AVERAGE',
        'option:2',
        'option:3',
      ]);
      expect(_offScheme(screen.semanticsIds), isEmpty);
      // A screen reader reads the label of the variant, not its identifier.
      expect(screen.semanticsTextOf('option:AVERAGE'), 'Середньозважена');
      expect(screen.semanticsTextOf('option:3'), 'Третя група');
    });

    testWidgets('rows of fields with a name are a table part: '
        '`table:<name>/<row>/field:<field>`', (tester) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 700,
          child: DsFieldRows(
            name: 'cash',
            rowCount: 2,
            rowKey: (i) => i,
            addKey: const Key('setup-add-cash'),
            onAdd: () {},
            onRemove: (_) {},
            cells: (_, i) => [
              SizedBox(
                width: 200,
                child: DsRowField(
                  field: 'amount',
                  child: TextField(
                    controller: TextEditingController(text: '${i + 1}00'),
                  ),
                ),
              ),
              SizedBox(
                width: 200,
                child: FieldEditor(
                  meta: const FieldMeta(
                    name: 'hireDate',
                    label: 'Дата',
                    kind: FieldKind.date,
                  ),
                  value: null,
                  onChanged: (_, _, {required commit}) {},
                ),
              ),
            ],
          ),
        ),
      );
      expect(screen.semanticsIds, [
        'table:cash',
        'table:cash/0/field:amount',
        'table:cash/0/field:hireDate',
        'action:cash-0-hireDate-calendar',
        'action:cash-remove-0',
        'table:cash/1/field:amount',
        'table:cash/1/field:hireDate',
        'action:cash-1-hireDate-calendar',
        'action:cash-remove-1',
        'action:setup-add-cash',
      ]);
      _expectWellFormed(screen, where: 'рядки полів');
      expect(
        screen.byId(TextFieldHarness.kind, 'table:cash/1/field:amount').text,
        '200',
      );
    });

    testWidgets('figures and cells are read by their addresses: '
        '`status:<list>.<pair>`, `grid:<table>/<row>/<column>`', (
      tester,
    ) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 700,
          height: 500,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const KeyValueList(
                semanticsId: 'setup-summary',
                items: [
                  KeyValue('Найменування', 'ТОВ «Зразок»', id: 'fullName'),
                  KeyValue('Адреса', '', id: 'address'),
                  KeyValue('Без імені', 'значення'),
                ],
              ),
              const SimpleTable(
                semanticsId: 'setup-entries',
                columns: [
                  SimpleColumn('№'),
                  SimpleColumn('Дт', id: 'dr'),
                  SimpleColumn('Сума', numeric: true, id: 'amount'),
                ],
                rows: [
                  [SimpleCell('1'), SimpleCell('311'), SimpleCell('45 000,00')],
                ],
              ),
              Expanded(
                child: DenseTable<(String, String)>(
                  semanticsId: 'closing.steps',
                  columns: [
                    GridColumn(label: 'Крок', value: (r) => r.$1, id: 'step'),
                    GridColumn(
                      label: 'Статус',
                      value: (r) => r.$2,
                      id: 'status',
                    ),
                    // Every column has its id, so its cells are addressed too.
                    GridColumn(
                      id: 'unnamed',
                      label: 'Без імені',
                      value: (r) => 'x',
                    ),
                  ],
                  rows: const [
                    ('Амортизація', 'Виконано'),
                    ('ПДВ', 'Пропущено'),
                  ],
                ),
              ),
            ],
          ),
        ),
      );
      expect(screen.semanticsIds, [
        'status:setup-summary',
        'status:setup-summary.fullName',
        'status:setup-summary.address',
        'grid:setup-entries',
        'grid:setup-entries/0/dr',
        'grid:setup-entries/0/amount',
        'grid:closing.steps',
        'grid:closing.steps/0',
        'grid:closing.steps/0/step',
        'grid:closing.steps/0/status',
        'grid:closing.steps/0/unnamed',
        'grid:closing.steps/1',
        'grid:closing.steps/1/step',
        'grid:closing.steps/1/status',
        'grid:closing.steps/1/unnamed',
      ]);
      _expectWellFormed(screen, where: 'показники й клітинки');
      expect(
        screen.semanticsTextOf('status:setup-summary.fullName'),
        'Найменування\nТОВ «Зразок»',
      );
      expect(
        screen.semanticsTextOf('status:setup-summary.address'),
        'Адреса\n—',
      );
      expect(
        screen.semanticsTextOf('grid:setup-entries/0/amount'),
        '45 000,00',
      );
      expect(
        screen.semanticsTextOf('grid:closing.steps/1/status'),
        'Пропущено',
      );
    });

    testWidgets('a banner and a segment with a text key: `status:<key>`, '
        '`tab:<key>`; a full `grid:…` / `dialog:…` id is taken as it is', (
      tester,
    ) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 700,
          height: 300,
          child: Column(
            children: [
              NoticeBanner(
                key: const Key('report-notice-0'),
                tone: StatusTone.info,
                text: 'Звіт сформовано за даними на 31.10.2026',
                actions: [
                  TextButton(
                    key: const Key('report-notice-open'),
                    onPressed: () {},
                    child: const Text('Відкрити'),
                  ),
                ],
              ),
              AppSegmented<bool>(
                segments: const [
                  AppSegment(false, 'Форми', key: Key('regforms-view-forms')),
                  AppSegment(
                    true,
                    'Журнал подань',
                    key: Key('regforms-view-journal'),
                  ),
                ],
                selected: false,
                onChanged: (_) {},
              ),
              Expanded(
                child: DenseTable<String>(
                  semanticsId: 'grid:attachments',
                  columns: [
                    GridColumn(id: 'file', label: 'Файл', value: (r) => r),
                  ],
                  rows: const ['акт.pdf'],
                ),
              ),
            ],
          ),
        ),
      );
      expect(screen.semanticsIds, [
        'status:report-notice-0',
        'action:report-notice-open',
        'tab:regforms-view-forms',
        'tab:regforms-view-journal',
        'grid:attachments',
        'grid:attachments/0',
        // A cell of a column, by the column's `id`.
        'grid:attachments/0/file',
      ]);
      expect(
        screen.semanticsTextOf('status:report-notice-0'),
        'Звіт сформовано за даними на 31.10.2026',
      );
    });

    testWidgets('an AppDialog without a key and a semanticsId has no '
        'identifier', (tester) async {
      await openDialog<void>(
        tester,
        (context) => showAppDialog<void>(
          context,
          builder: (_) => const AppDialog(title: 'Інфо', child: Text('Текст')),
        ),
      );
      final screen = ScreenHarness(tester);
      expect(screen.dialog.title, 'Інфо');
      expect(
        screen.semanticsIds.where((id) => id.startsWith('dialog:')),
        isEmpty,
      );
      expect(screen.semanticsIds, contains('action:dismiss'));
    });
  });

  // The component gives a cell its address: every column of a table names
  // itself, so its cell is `grid:<table>/<row>/<id>` on every screen, and a
  // screen does not add its own identifiers. `GridColumn.id` is required, with
  // no exceptions.
  test('every GridColumn of lib/ names its column (id:)', () {
    final call = RegExp(r'(?<![\w.])GridColumn(<\w+>)?\(');
    final missing = [
      for (final (path, src) in scan.libSources())
        for (final m in call.allMatches(scan.blankCommentsAndStrings(src)))
          // A construction, not the declaration `const GridColumn({…})`.
          if (!scan.blankCommentsAndStrings(src).startsWith('{', m.end) &&
              !scan
                  .namedArgsAt(scan.blankCommentsAndStrings(src), m.end - 1)
                  .containsKey('id'))
            '$path:${scan.lineOf(src, m.start)}',
    ];
    expect(missing, isEmpty);
  });
}
