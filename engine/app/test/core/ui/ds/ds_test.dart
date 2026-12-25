// Each harness of the design system (test/core/ui/ds/) against its
// component: buttons, fields, tables, dialogs, pages and tabs, states.
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/async_view/async_view.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/core/ui/page_frame/page_frame.dart';
import 'package:oblik/core/ui/split_pane/split_pane.dart';
import 'package:oblik/features/documents/document_status.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';

Future<ScreenHarness> _pump(
  WidgetTester tester,
  Widget child, {
  Size size = const Size(1200, 1000),
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(
          standardRpc()..onValue('ui.prefs.set', {'ok': true}),
        ),
        keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
      ],
      child: MaterialApp(
        theme: AppTheme.of(),
        home: Scaffold(body: child),
      ),
    ),
  );
  await HarnessSettle.run(tester);
  return ScreenHarness(tester);
}

/// A context under the scaffold, to open dialogs and snack bars from.
BuildContext _context(ScreenHarness screen) =>
    screen.first(WidgetHarness.ofType<Scaffold>()).element;

/// Opens [show] and keeps its answer.
Future<List<Object?>> _open<T>(
  ScreenHarness screen,
  Future<T?> Function(BuildContext context) show,
) async {
  final answer = <Object?>[];
  unawaited(show(_context(screen)).then(answer.add));
  await screen.settle();
  return answer;
}

void main() {
  group('buttons', () {
    testWidgets('label, state, look, busy, danger colours, split menu', (
      tester,
    ) async {
      // The busy button spins for ever.
      HarnessSettle.framesOnly();
      final pressed = <String>[];
      final screen = await _pump(
        tester,
        ActionBar(
          children: [
            FilledButton(
              key: const Key('filled'),
              onPressed: () => pressed.add('filled'),
              child: const Text('Провести (Ctrl+Enter)'),
            ),
            const OutlinedButton(
              key: Key('off'),
              onPressed: null,
              child: Text('Записати'),
            ),
            DangerButton.outlined(
              key: const Key('danger'),
              onPressed: () => pressed.add('danger'),
              label: const Text('Розпровести'),
            ),
            BusyButton(
              key: const Key('busy'),
              busy: true,
              onPressed: () {},
              icon: DsIcons.print,
              label: const Text('Друк'),
            ),
            ToolbarIconButton(
              key: const Key('icon'),
              tooltip: 'Оновити (F5)',
              icon: DsIcons.refresh,
              dense: true,
              onPressed: () => pressed.add('icon'),
            ),
            CreateButton(
              key: const Key('create'),
              onPressed: () => pressed.add('create'),
            ),
            GenerateButton(key: const Key('run'), onPressed: () {}),
            SplitButton(
              icon: DsIcons.print,
              label: const Text('Друк'),
              onPressed: () => pressed.add('print'),
              menuEnabled: true,
              menuChildren: [
                MenuItemButton(
                  key: const Key('pdf'),
                  onPressed: () => pressed.add('pdf'),
                  child: const Text('PDF'),
                ),
              ],
            ),
          ],
        ),
      );
      final filled = screen.byKey(ButtonHarness.kind, const Key('filled'));
      expect(filled.label, 'Провести (Ctrl+Enter)');
      expect(filled.look, ButtonLook.filled);
      expect(filled.isEnabled, isTrue);
      expect(filled.buttonSize.height, DsSize.barButton);
      await filled.tap();
      expect(
        screen.byKey(ButtonHarness.kind, const Key('off')).isEnabled,
        isFalse,
      );

      final danger = screen.byKey(
        DangerButtonHarness.kind,
        const Key('danger'),
      );
      expect(danger.buttonKind, DsButtonKind.outlined);
      expect(danger.label, 'Розпровести');
      final scheme = AppTheme.of().colorScheme;
      expect(danger.foregroundColor, scheme.error);
      await danger.tap();

      final busy = screen.byKey(BusyButtonHarness.kind, const Key('busy'));
      expect(busy.isBusy, isTrue);
      expect(busy.isEnabled, isFalse);

      final icon = screen.byKey(
        ToolbarIconButtonHarness.kind,
        const Key('icon'),
      );
      expect(icon.tooltip, 'Оновити (F5)');
      expect(icon.isDense, isTrue);
      expect(icon.look, ButtonLook.icon);
      await icon.tap();

      final create = screen.byKey(
        CreateButtonHarness.kind,
        const Key('create'),
      );
      expect(create.label, 'Створити (Ins)');
      expect(create.iconSize, DsSize.iconMd);
      await create.tap();
      final run = screen.byKey(GenerateButtonHarness.kind, const Key('run'));
      expect(run.label, 'Сформувати (Ctrl+Enter)');
      expect(run.isBusy, isFalse);

      final split = screen.first(SplitButtonHarness.kind);
      expect(split.main.label, 'Друк');
      await split.tap();
      final menu = await split.openMenu();
      expect(menu.isOpen, isTrue);
      expect(menu.labels, ['PDF']);
      await menu.choose(const Key('pdf'));
      expect(menu.isOpen, isFalse);
      expect(pressed, ['filled', 'danger', 'icon', 'create', 'print', 'pdf']);
    });
  });

  group('fields', () {
    testWidgets('FieldEditor by name: text, enum, flag, reference, date', (
      tester,
    ) async {
      final changes = <String, Object?>{};
      FieldEditor editor(FieldMeta meta, {Object? value, String? repr}) =>
          FieldEditor(
            meta: meta,
            value: value,
            repr: repr,
            errorText: meta.name == 'amount' ? 'Помилка суми' : null,
            onChanged: (v, _, {required commit}) {
              if (commit) changes[meta.name] = v;
            },
          );
      final screen = await _pump(
        tester,
        SizedBox(
          width: 400,
          child: Column(
            children: [
              editor(
                const FieldMeta(
                  name: 'comment',
                  label: 'Коментар',
                  kind: FieldKind.string,
                ),
                value: 'Було',
              ),
              editor(
                const FieldMeta(
                  name: 'amount',
                  label: 'Сума',
                  kind: FieldKind.amount,
                  required: true,
                ),
                value: '10.00',
              ),
              editor(
                const FieldMeta(
                  name: 'vatMode',
                  label: 'ПДВ',
                  kind: FieldKind.enum_,
                  enumValues: [
                    EnumValue(value: 'ON_TOP', label: 'Зверху'),
                    EnumValue(value: 'INCLUDED', label: 'У т.ч.'),
                  ],
                ),
                value: 'ON_TOP',
              ),
              editor(
                const FieldMeta(
                  name: 'flag',
                  label: 'Ознака',
                  kind: FieldKind.bool_,
                ),
                value: false,
              ),
              editor(
                const FieldMeta(
                  name: 'counterparty',
                  label: 'Контрагент',
                  kind: FieldKind.ref,
                  refType: 'counterparty',
                ),
                value: alphaId,
                repr: 'ТОВ «Альфа»',
              ),
              editor(
                const FieldMeta(
                  name: 'date',
                  label: 'Дата',
                  kind: FieldKind.date,
                ),
                value: '2026-03-15',
              ),
            ],
          ),
        ),
      );
      expect(screen.fields.map((f) => f.name), [
        'comment',
        'amount',
        'vatMode',
        'flag',
        'counterparty',
        'date',
      ]);
      final comment = screen.field('comment');
      expect(comment.text, 'Було');
      expect(comment.label, 'Коментар');
      await comment.commitText('Стало');
      expect(changes['comment'], 'Стало');

      final amount = screen.field('amount');
      expect(amount.label, 'Сума *');
      expect(amount.isRequired, isTrue);
      expect(amount.errorText, 'Помилка суми');
      expect(amount.fieldKind, FieldKind.amount);

      final vat = screen.field('vatMode');
      expect(vat.text, 'Зверху');
      expect(vat.dropdown.options, ['—', 'Зверху', 'У т.ч.']);
      await vat.choose('У т.ч.');
      expect(changes['vatMode'], 'INCLUDED');

      final flag = screen.field('flag');
      expect(flag.isChecked, isFalse);
      await flag.toggle();
      expect(changes['flag'], true);

      final ref = screen.field('counterparty');
      expect(ref.text, 'ТОВ «Альфа»');
      expect(ref.chooseButton, isShown);
      expect(ref.clearButton.tooltip, 'Очистити (Shift+F4)');
      await ref.clear();
      expect(changes.containsKey('counterparty'), isTrue);
      expect(changes['counterparty'], isNull);

      final date = screen.field('date');
      expect(date.text, '15.03.2026');
      expect(date.hintText, 'ДД.ММ.РРРР');
      expect(date.calendarButton, isShown);
      expect(date.isEnabled, isTrue);
    });

    testWidgets('ds fields: search, value, read-only, list, flag, buttons', (
      tester,
    ) async {
      String? searched;
      var cleared = 0;
      int? year;
      var checked = false;
      var chosen = 0;
      final screen = await _pump(
        tester,
        StatefulBuilder(
          builder: (context, setState) => SizedBox(
            width: 400,
            child: Column(
              children: [
                DsSearchField(
                  key: const Key('search'),
                  label: 'Пошук',
                  hint: 'Код або назва',
                  onChanged: (v) => searched = v,
                  onClear: () => cleared++,
                ),
                DsValueField(
                  label: 'Група',
                  text: 'Товари',
                  actions: [
                    DsFieldButton(
                      id: 'test-1',
                      icon: DsIcons.more,
                      tooltip: 'Вибрати',
                      onPressed: () => chosen++,
                    ),
                  ],
                ),
                const DsReadOnlyField(label: 'Номер', text: '00012'),
                DsDropdownField<int>(
                  key: const Key('year'),
                  label: 'Рік',
                  value: year,
                  items: const [
                    DropdownMenuItem(value: 2025, child: Text('2025')),
                    DropdownMenuItem(value: 2026, child: Text('2026')),
                  ],
                  onChanged: (v) => setState(() => year = v),
                ),
                DsCheckboxField(
                  label: 'Закрито',
                  value: checked,
                  onChanged: (v) => setState(() => checked = v),
                ),
                DsInlineDropdown<String>(
                  value: 'a',
                  items: const [
                    DropdownMenuItem(value: 'a', child: Text('Стаття')),
                  ],
                  onChanged: (_) {},
                ),
                const TextField(
                  decoration: InputDecoration(labelText: 'Назва'),
                ),
              ],
            ),
          ),
        ),
      );
      final search = screen.byKey(
        DsSearchFieldHarness.kind,
        const Key('search'),
      );
      expect(search.label, 'Пошук');
      expect(search.hint, 'Код або назва');
      await search.search('альф');
      expect(search.text, 'альф');
      expect(searched, 'альф');
      await search.clear();
      expect(cleared, 1);

      final value = screen.first(DsValueFieldHarness.kind);
      expect(value.label, 'Група');
      expect(value.text, 'Товари');
      expect(value.isReadOnly, isFalse);
      final button = value.button('Вибрати');
      expect(button.icon, DsIcons.more);
      expect(button.buttonSize, const Size.square(DsSize.fieldButton));
      expect(button.isWrappedInExcludeFocus, isFalse);
      await button.tap();
      expect(chosen, 1);

      final number = screen.first(DsReadOnlyFieldHarness.kind);
      expect(
        (number.label, number.text, number.isEnabled),
        ('Номер', '00012', false),
      );

      final list = screen.byKey(DsDropdownHarness.kind, const Key('year'));
      expect(list.label, 'Рік');
      expect(list.value, '');
      expect(list.options, ['2025', '2026']);
      await list.open();
      expect(list.isOpen, isTrue);
      expect(list.shownOptions, ['2025', '2026']);
      await list.choose('2026');
      expect(list.isOpen, isFalse);
      expect(list.value, '2026');
      expect(year, 2026);

      final flag = screen.first(DsCheckboxHarness.kind);
      expect(flag.label, 'Закрито');
      await flag.toggle();
      expect(flag.isChecked, isTrue);

      expect(screen.first(DsInlineDropdownHarness.kind).isEnabled, isTrue);
      expect(screen.textField('Назва').isEnabled, isTrue);
      expect(screen.all(DsFieldButtonHarness.kind), hasLength(2));
    });
  });

  group('tables', () {
    testWidgets('DenseTable: columns, cells, selection, sort, keys, footer', (
      tester,
    ) async {
      final opened = <String>[];
      final rows = [('Бета', '2'), ('Альфа', '10'), ('Гама', '1')];
      final screen = await _pump(
        tester,
        DenseTable<(String, String)>(
          columns: [
            GridColumn(id: 'name', label: 'Назва', value: (r) => r.$1),
            GridColumn(
              id: 'qty',
              role: ColumnRole.amount,
              label: 'Кількість',
              value: (r) => r.$2,
            ),
          ],
          rows: rows,
          onActivate: (_, r) => opened.add(r.$1),
          footer: const GridFooter(children: [Text('Разом: 13')]),
        ),
      );
      final table = screen.first(DenseTableHarness.kind);
      expect(table.columns, ['Назва', 'Кількість']);
      expect(table.rowCount, 3);
      expect(table.rowsShown, 3);
      expect(table.cell(0, 'Назва').text, 'Бета');
      expect(table.row(1).cellTexts, ['Альфа', '10']);
      expect(table.columnTexts('Назва'), ['Бета', 'Альфа', 'Гама']);
      expect(table.footer.text, 'Разом: 13');

      await table.select(2);
      expect(table.selectedIndex, 2);
      expect(table.hasFocus, isTrue);
      await table.keys.arrowUp();
      expect(table.selectedPosition, 1);
      await table.openSelected();
      expect(opened, ['Альфа']);
      await table.rowWithText('Гама').open();
      expect(opened, ['Альфа', 'Гама']);

      await table.sortBy('Кількість');
      expect(table.sort?.key, 'Кількість');
      expect(table.columnTexts('Кількість'), ['1', '2', '10']);
      expect(table.cell(0, 'Назва').text, 'Гама');
      expect(() => table.columnIndex('Ціна'), throwsA(isA<HarnessFailure>()));
    });

    testWidgets('an empty DenseTable, SimpleTable and KeyValueList', (
      tester,
    ) async {
      final screen = await _pump(
        tester,
        Column(
          children: [
            SizedBox(
              height: 120,
              child: DenseTable<String>(
                columns: [
                  GridColumn(id: 'name', label: 'Назва', value: (r) => r),
                ],
                rows: const [],
                emptyText: 'Немає документів',
              ),
            ),
            const SimpleTable(
              columns: [SimpleColumn('Рядок'), SimpleColumn('Сума')],
              rows: [
                [SimpleCell('Дохід'), SimpleCell('100,00')],
                [SimpleCell('Витрати'), SimpleCell('40,00')],
              ],
            ),
            const KeyValueList(
              items: [KeyValue('Код', '42'), KeyValue('Назва', '')],
            ),
            const KeyValueLine(label: 'Ліміт', value: '1 000,00'),
          ],
        ),
      );
      final empty = screen.first(DenseTableHarness.kind);
      expect(empty.isEmpty, isTrue);
      expect(empty.emptyText, 'Немає документів');
      expect(empty.first(EmptyStateHarness.kind).isDense, isTrue);

      final simple = screen.first(SimpleTableHarness.kind);
      expect(simple.columns, ['Рядок', 'Сума']);
      expect(simple.rowCount, 2);
      expect(simple.cell(1, 'Сума'), '40,00');
      expect(simple.rowTexts(0), ['Дохід', '100,00']);

      final pairs = screen.first(KeyValueListHarness.kind);
      expect(pairs.labels, ['Код', 'Назва']);
      expect(pairs.value('Код'), '42');
      expect(pairs.value('Назва'), '—');
      expect(pairs.values, {'Код': '42', 'Назва': ''});
      final line = screen.first(KeyValueLineHarness.kind);
      expect((line.label, line.value), ('Ліміт', '1 000,00'));
    });
  });

  group('dialogs', () {
    testWidgets('AppDialog: title, buttons in order, Ctrl+Enter, Esc, cross', (
      tester,
    ) async {
      final screen = await _pump(tester, const SizedBox.expand());
      var submitted = 0;
      var answer = await _open<String>(
        screen,
        (c) => showAppDialog<String>(
          c,
          builder: (context) => AppDialog(
            key: const Key('dialog'),
            title: 'Назва бази',
            closeButton: true,
            actions: [
              OutlinedButton(onPressed: () {}, child: const Text('Інше')),
            ],
            // Ctrl+Enter is the main button itself
            primary: DialogPrimary.button(
              onPressed: () {
                submitted++;
                Navigator.of(context).pop('ok');
              },
              label: const Text('Створити'),
            ),
            child: const Text('Зміст'),
          ),
        ),
      );
      final dialog = screen.dialog;
      expect(dialog.title, 'Назва бази');
      expect(dialog.key, const Key('dialog'));
      expect(dialog.actionRowLabels, ['Скасувати', 'Інше', 'Створити']);
      expect(dialog.body.text, 'Зміст');
      expect(dialog.closeButton.tooltip, 'Закрити (Esc)');
      expect(dialog.frameRect.width, 560);
      expect(screen.dialogCount, 1);
      await dialog.submit();
      expect(submitted, 1);
      expect(answer, ['ok']);
      expect(dialog, isNotShown);

      answer = await _open<String>(
        screen,
        (c) => showAppDialog<String>(
          c,
          builder: (_) =>
              const AppDialog(title: 'Питання', child: SizedBox(height: 10)),
        ),
      );
      await screen.dialog.close();
      expect(answer, [null]);
    });

    testWidgets('confirm, unsaved changes and drill menu dialogs', (
      tester,
    ) async {
      final screen = await _pump(tester, const SizedBox.expand());
      var answer = await _open<bool>(
        screen,
        (c) => showConfirmDialog(
          c,
          title: 'Розпровести?',
          message: 'Рухи буде вилучено',
          confirmLabel: 'Розпровести',
          destructive: true,
        ),
      );
      final ask = screen.confirmDialog;
      expect(ask.title, 'Розпровести?');
      expect(ask.message, 'Рухи буде вилучено');
      expect(ask.isDestructive, isTrue);
      expect(ask.cancelButton.hasFocus, isTrue);
      expect(ask.confirmButton.label, 'Розпровести');
      await ask.confirm();
      expect(answer, [true]);

      answer = await _open<UnsavedChoice>(
        screen,
        (c) => showUnsavedChangesDialog(
          c,
          title: 'Закрити документ?',
          message: 'Зміни не записано',
          keyPrefix: 'doc-leave',
        ),
      );
      final unsaved = screen.unsavedDialog(prefix: 'doc-leave');
      expect(unsaved.prefix, 'doc-leave');
      expect(unsaved.title, 'Закрити документ?');
      expect(unsaved.saveButton.hasFocus, isTrue);
      expect(unsaved.stayButton.label, 'Продовжити редагування');
      await unsaved.discard();
      expect(answer, [UnsavedChoice.discard]);

      answer = await _open<String>(
        screen,
        (c) => showAppDialog<String>(
          c,
          builder: (_) => const DrillMenuDialog<String>(
            title: 'Відкрити',
            options: [
              DrillMenuOption(value: 'doc', label: 'Документ'),
              DrillMenuOption(value: 'card', label: 'Картку', selected: true),
            ],
            sections: [
              ('Звіти', [DrillMenuOption(value: 'osv', label: 'ОСВ')]),
            ],
          ),
        ),
      );
      final menu = screen.drillMenu;
      expect(menu.labels, ['Документ', 'Картку', 'ОСВ']);
      expect(menu.headings, ['Звіти']);
      expect(menu.selectedLabel, 'Картку');
      expect(menu.focusedLabel, 'Картку');
      expect(menu.entry('Документ').isSelected, isFalse);
      await menu.choose('ОСВ');
      expect(answer, ['osv']);
    });

    testWidgets('month picker: the year, the focused month, a choice', (
      tester,
    ) async {
      final screen = await _pump(tester, const SizedBox.expand());
      final answer = await _open<Period>(
        screen,
        (c) => showMonthPicker(c, Period(2026, 3), today: '2026-03-20'),
      );
      final picker = screen.monthPicker;
      expect(picker.year, 2026);
      expect(picker.focusedMonth, 3);
      expect(picker.chosenMonth, 3);
      expect(picker.currentMonthButton, isShown);
      await picker.nextYear();
      expect(picker.year, 2027);
      await picker.previousYear();
      await picker.previousYear();
      await picker.choose(11);
      expect(answer, [Period(2025, 11)]);
    });
  });

  testWidgets('calendar: a day chosen and confirmed', (tester) async {
    final screen = await _pump(tester, const SizedBox.expand());
    final answer = await _open<DateTime>(
      screen,
      (c) => showAppDatePicker(
        context: c,
        initialDate: DateTime(2026, 3, 15),
        firstDate: DateTime(2000),
        lastDate: DateTime(2100),
      ),
    );
    final calendar = screen.datePicker;
    expect(calendar.initialDate, DateTime(2026, 3, 15));
    await calendar.chooseDay(20);
    await calendar.confirm();
    expect(answer, [DateTime(2026, 3, 20)]);
    expect(calendar, isNotShown);
  });

  testWidgets('calendar: a date of birth before 2000 can be chosen', (
    tester,
  ) async {
    final screen = await _pump(tester, const SizedBox.expand());
    final answer = await _open<DateTime>(
      screen,
      (c) => showAppDatePicker(context: c, initialDate: DateTime(1985, 5, 1)),
    );
    final calendar = screen.datePicker;
    expect(calendar.initialDate, DateTime(1985, 5, 1));
    await calendar.chooseDay(12);
    await calendar.confirm();
    expect(answer, [DateTime(1985, 5, 12)]);
  });

  testWidgets('calendar: a typed date outside the range opens at the bound', (
    tester,
  ) async {
    final screen = await _pump(tester, const SizedBox.expand());
    await _open<DateTime>(
      screen,
      (c) => showAppDatePicker(context: c, initialDate: DateTime(1850, 1, 1)),
    );
    expect(screen.datePicker.initialDate, kFirstPickableDate);
    await screen.datePicker.cancel();
  });

  group('pages and tabs', () {
    testWidgets('PageFrame, TitledCard, SectionTitle, BusyBar', (tester) async {
      // The busy line runs for ever.
      HarnessSettle.framesOnly();
      var back = 0;
      var tapped = 0;
      final screen = await _pump(
        tester,
        PageFrame(
          title: 'Контрагенти',
          subtitle: '12 елементів',
          busy: true,
          leading: ToolbarIconButton(
            tooltip: 'Закрити (Esc)',
            icon: DsIcons.arrowLeft,
            onPressed: () => back++,
          ),
          actions: [
            CreateButton(onPressed: () {}),
            ToolbarIconButton(
              tooltip: 'Оновити',
              icon: DsIcons.refresh,
              onPressed: () {},
            ),
          ],
          child: Column(
            children: [
              TitledCard(
                title: 'Огляд',
                actions: [
                  TextButton(onPressed: () {}, child: const Text('Усі')),
                ],
                onTap: () => tapped++,
                child: const Text('Тіло'),
              ),
              const TitledCard.expandable(
                title: 'Баланс',
                child: Text('Рядки балансу'),
              ),
              const SectionTitle.minor('Таблиця'),
            ],
          ),
        ),
      );
      final page = screen.first(PageFrameHarness.kind);
      expect(page.title, 'Контрагенти');
      expect(page.subtitle, '12 елементів');
      expect(page.isBusy, isTrue);
      expect(page.actionLabels, ['Створити (Ins)', 'Оновити']);
      expect(screen.first(BusyBarHarness.kind).isBusy, isTrue);
      await page.back();
      expect(back, 1);

      final card = page.first(TitledCardHarness.kind);
      expect(card.title, 'Огляд');
      expect(card.heading.text, 'Огляд');
      expect(card.actions.single.label, 'Усі');
      expect(card.body.text, 'Тіло');
      await card.tap();
      expect(tapped, 1);

      final balance = page.at(TitledCardHarness.kind, 1);
      expect(balance.isExpandable, isTrue);
      expect(balance.isExpanded, isFalse);
      await balance.toggle();
      expect(balance.isExpanded, isTrue);

      final minor = page.where(
        SectionTitleHarness.kind,
        (t) => t.isMinor,
        what: 'другорядний',
      );
      expect(minor.text, 'Таблиця');
    });

    testWidgets('SectionTabs, a controlled AppTabBar, AppSegmented', (
      tester,
    ) async {
      var table = 0;
      var mode = 'all';
      final screen = await _pump(
        tester,
        StatefulBuilder(
          builder: (context, setState) => Column(
            children: [
              SizedBox(
                height: 200,
                child: SectionTabs(
                  tabs: const [AppTab('Загальні'), AppTab('Друк', count: 2)],
                  children: const [
                    TextField(decoration: InputDecoration(labelText: 'Поле')),
                    Text('Форми друку'),
                  ],
                ),
              ),
              AppTabBar(
                key: const Key('tables'),
                tabs: const [
                  AppTab('Товари', key: Key('tab-goods'), count: 1),
                  AppTab('Послуги', key: Key('tab-services'), tooltip: 'Є'),
                ],
                selected: table,
                onSelected: (i) => setState(() => table = i),
              ),
              AppSegmented<String>(
                key: const Key('mode'),
                segments: const [
                  AppSegment('all', 'Усі'),
                  AppSegment('drafts', 'Чернетки'),
                ],
                selected: mode,
                onChanged: (v) => setState(() => mode = v),
              ),
            ],
          ),
        ),
      );
      final tabs = screen.first(SectionTabsHarness.kind);
      expect(tabs.labels, ['Загальні', 'Друк (2)']);
      expect(tabs.selectedLabel, 'Загальні');
      await screen.textField('Поле').focus();
      await tabs.tabBar.next();
      expect(tabs.selectedLabel, 'Друк (2)');
      await tabs.select('Загальні');
      expect(tabs.selectedLabel, 'Загальні');

      final bar = screen.byKey(AppTabBarHarness.kind, const Key('tables'));
      expect(bar.selectedIndex, 0);
      expect(bar.tabKeys, [const Key('tab-goods'), const Key('tab-services')]);
      expect(bar.tooltips, [null, 'Є']);
      expect(bar.tab('Товари').text, 'Товари (1)');
      await bar.select('Послуги');
      expect(bar.selectedLabel, 'Послуги');

      final seg = screen.byKey(AppSegmentedHarness.kind, const Key('mode'));
      expect(seg.labels, ['Усі', 'Чернетки']);
      expect(seg.selectedLabel, 'Усі');
      expect(seg.showsSelectedIcon, isFalse);
      expect(seg.height, DsSize.button);
      await seg.select('Чернетки');
      expect(seg.selectedLabel, 'Чернетки');
      expect(mode, 'drafts');
    });
  });

  group('states', () {
    testWidgets('banner, statuses, empty and loading states', (tester) async {
      // The spinner of the loading state spins forever.
      HarnessSettle.framesOnly();
      var closed = 0;
      final screen = await _pump(
        tester,
        Column(
          children: [
            NoticeBanner(
              tone: StatusTone.warning,
              text: 'Курс застарів',
              details: const ['USD: 01.03.2026'],
              onClose: () => closed++,
            ),
            const StatusBadge(
              tone: StatusTone.success,
              icon: DsIcons.tick,
              label: 'Діє',
            ),
            const DocStatusBadge(status: DocStatus.posted),
            const StatusPill(tone: StatusTone.error, label: 'Прострочено: 2'),
            const StatusDot(tone: StatusTone.success, tooltip: 'Зʼєднано'),
            const LoadingIndicator(label: 'Чекаємо'),
            EmptyState(
              message: 'Немає документів',
              action: TextButton(
                onPressed: () {},
                child: const Text('Створити'),
              ),
            ),
          ],
        ),
      );
      final banner = screen.first(NoticeBannerHarness.kind);
      expect(banner.tone, StatusTone.warning);
      expect(banner.message, 'Курс застарів');
      expect(banner.details, ['USD: 01.03.2026']);
      expect(banner.isStrip, isFalse);
      expect(
        banner.backgroundColor,
        AppTheme.of().colorScheme.toneContainer(StatusTone.warning),
      );
      await banner.close();
      expect(closed, 1);

      final badges = screen.all(StatusBadgeHarness.kind);
      expect(badges.map((b) => b.label), ['Діє', 'Проведено']);
      expect(badges.last.tone, StatusTone.success);
      expect(badges.first.isIconOnly, isFalse);
      expect(
        badges.first.color,
        AppTheme.of().colorScheme.toneColor(StatusTone.success),
      );
      final pill = screen.first(StatusPillHarness.kind);
      expect((pill.tone, pill.label), (StatusTone.error, 'Прострочено: 2'));
      expect(
        pill.backgroundColor,
        AppTheme.of().colorScheme.toneContainer(StatusTone.error),
      );
      expect(screen.first(StatusDotHarness.kind).tooltip, 'Зʼєднано');
      expect(screen.first(LoadingHarness.kind).label, 'Чекаємо');
      final empty = screen.first(EmptyStateHarness.kind);
      expect(empty.message, 'Немає документів');
      expect(empty.action.label, 'Створити');
    });

    testWidgets('AsyncView: error with «Повторити», then data', (tester) async {
      AsyncValue<String> value = AsyncValue.error(
        const UserErrorForTest('Немає зʼєднання'),
        StackTrace.empty,
      );
      var retried = 0;
      final screen = await _pump(
        tester,
        StatefulBuilder(
          builder: (context, setState) => AsyncView<String>(
            value: value,
            onRetry: () => setState(() {
              retried++;
              value = const AsyncValue.data('Дані');
            }),
            data: Text.new,
          ),
        ),
      );
      final view = screen.first(AsyncViewHarness.kind);
      expect(view.hasError, isTrue);
      expect(view.isLoading, isFalse);
      expect(view.error.message, contains('Немає зʼєднання'));
      expect(view.error.canRetry, isTrue);
      await view.error.retry();
      expect(retried, 1);
      expect(view.hasError, isFalse);
      expect(view, showsText('Дані'));
    });

    testWidgets('snack bar: message, tone, action', (tester) async {
      var undone = 0;
      final screen = await _pump(tester, const SizedBox.expand());
      showSnack(
        _context(screen),
        'Документ записано',
        tone: StatusTone.success,
        action: SnackAction('Скасувати', () => undone++),
      );
      await screen.settle();
      final snack = screen.snack;
      expect(snack.message, 'Документ записано');
      expect(snack.actionLabel, 'Скасувати');
      expect(snack.duration, DsSnack.withAction);
      expect(screen.snackMessages, ['Документ записано']);
      await snack.tapAction();
      expect(undone, 1);
    });

    testWidgets('SplitPane: the divider, the panes, collapsing', (
      tester,
    ) async {
      final screen = await _pump(
        tester,
        const SplitPane(
          id: 'docForm.bottom',
          initialSecond: 0.3,
          first: ColoredBox(color: Colors.transparent),
          second: ColoredBox(color: Colors.transparent),
        ),
        size: const Size(1000, 700),
      );
      final pane = screen.first(SplitPaneHarness.kind);
      expect(pane.id, 'docForm.bottom');
      expect(pane.isCollapsed, isFalse);
      expect(pane.fraction, 0.3);
      expect(pane.divider, isShown);
      expect(pane.secondSize.height, lessThan(pane.firstSize.height));
      await pane.dragDivider(const Offset(0, -100));
      expect(pane.fraction, greaterThan(0.3));
      await pane.focusDivider();
      await pane.keys.enter();
      expect(pane.isCollapsed, isTrue);
      await pane.toggle();
      expect(pane.isCollapsed, isFalse);
    });
  });
}

/// An error whose text the panel shows as is.
class UserErrorForTest implements Exception {
  const UserErrorForTest(this.message);

  final String message;

  @override
  String toString() => message;
}
