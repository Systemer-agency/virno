// Drives the setup wizard (`SetupWizardPage`): the step in the title bar, the
// fields by their draft path (the fields of the form are named by it,
// `field:<path>`; the boxes the form cannot draw yet, such as amounts and
// balance rows, have the keys `setup-<path>`), the kinds of the subject, the
// balance tabs and their rows, «Далі» and «Створити» (`action-next`,
// `action-create`).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/setup/setup_wizard_page/setup_wizard_page.dart';

import '../../../harness_core/harness.dart';

class SetupWizardPageHarness extends Harness {
  SetupWizardPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SetupWizardPageHarness>(
    'майстер нового підприємства',
    _isPage,
    SetupWizardPageHarness.new,
  );

  static bool _isPage(Widget w) => w is SetupWizardPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// «Крок 3 з 9: Система оподаткування».
  String? get stepTitle => page.subtitle;

  /// The entry of the step [name] in the list on the left
  /// (`setup-step-<name>`).
  WidgetHarness step(String name) =>
      byKey(WidgetHarness.kind, Key('setup-step-$name'));

  /// The step names, in order, from the list on the left (on a phone, from the
  /// line over the step): those of the core and of the module parts
  /// (`setup-step-<name>`).
  List<String> get stepNames => [
    for (final e in inside(
      find.byWidgetPredicate(
        (w) =>
            (w is ListTile || w is Tab) &&
            w.key is ValueKey<String> &&
            (w.key! as ValueKey<String>).value.startsWith('setup-step-'),
      ),
    ).evaluate())
      (e.widget.key! as ValueKey<String>).value.substring('setup-step-'.length),
  ];

  /// Whether the steps are in a line above the step (a phone), not in a list
  /// beside it.
  bool get stepsInLine =>
      keyed(const Key('setup-steps-strip')).evaluate().isNotEmpty;

  /// Whether step [name] is visible within the step line of a phone.
  bool stepInSight(String name) {
    final strip = byKey(WidgetHarness.kind, const Key('setup-steps-strip'));
    final r = step(name).rect;
    final s = strip.rect;
    return r.left >= s.left - 0.5 && r.right <= s.right + 0.5;
  }

  /// The text box for the draft [path]: that of the form field with that name,
  /// or the separate box `setup-<path>` (an amount).
  TextFieldHarness input(String path) {
    final f = field(path);
    return f.exists
        ? f.first(TextFieldHarness.kind)
        : byKey(TextFieldHarness.kind, Key('setup-$path'));
  }

  /// Scrolls to the field of [path] and types [text] into it.
  Future<void> type(String path, String text) async {
    final f = input(path);
    await f.ensureVisible();
    await f.enterText(text);
  }

  /// The kinds of the subject: `field:legalForm`, radio buttons
  /// `option:<code>`.
  DsRadioGroupHarness get kinds => field('legalForm').radio;

  /// Clicks the kind of the subject [code] (`option:<code>`).
  Future<void> chooseKind(String code) => kinds.choose(code);

  /// Clicks the yes/no box of [path].
  Future<void> toggle(String path) => field(path).checkbox.tap();

  /// The dropdown of [path] while it has the value [value].
  DsDropdownHarness choice(String path, String value) => where(
    FieldHarness.kind,
    (f) => f.name == path && f.value == value,
    what: '«$path» = «$value»',
  ).dropdown;

  /// The option [key] of the accounting policy on the step «Облікова
  /// політика»: the field named by its path in the draft, `policy.<key>`
  /// (`policy.closing.doubtfulDebts.method`, `policy.inventoryMethod`).
  FieldHarness policyOption(String key) => field('policy.$key');

  /// The names of the step's fields, in order.
  List<String> get fieldNames => [for (final f in fields) f.name];

  /// «Контролюючий орган (ДПІ)» is a reference field: F4 opens the choice.
  FieldHarness get taxOffice => field('requisites.taxOffice');

  ButtonHarness get nextButton =>
      byKey(ButtonHarness.kind, const Key('action-next'));
  ButtonHarness get createButton =>
      byKey(ButtonHarness.kind, const Key('action-create'));
  ButtonHarness get backButton =>
      byKey(ButtonHarness.kind, const Key('action-back'));

  /// «Далі».
  Future<void> next() => nextButton.tap();

  /// «Створити».
  Future<void> create() => createButton.tap();

  /// «Дата державної реєстрації» of the step «Система оподаткування»
  /// (`field:tax.registrationDate`, a payer of the single tax): typed as
  /// `16.03.2026`.
  TextFieldHarness get registrationDate => input('tax.registrationDate');

  /// The month accounting starts in (`field:start.date`): typed as
  /// `10.2026`, F4 opens the choice of a month.
  TextFieldHarness get startMonth => input('start.date');

  /// Presses F4 in the month of the start of accounting, then picks month
  /// [month] of [year], whatever the year of the machine is.
  Future<void> pickStart(int month, {int year = 2026}) async {
    await startMonth.focus();
    await keys.openPicker();
    final picker = screen.monthPicker;
    while (picker.year > year) {
      await picker.previousYear();
    }
    while (picker.year < year) {
      await picker.nextYear();
    }
    await picker.choose(month);
  }

  /// A value of the balance control `status:setup-balance.<figure>` (`debit`,
  /// `credit`, `state`): «Дт 00: 45 000,00».
  String balanceFigure(String figure) =>
      byId(WidgetHarness.kind, 'status:setup-balance.$figure').text;

  /// The control of 00 (`status:setup-balance.state`), shown where a difference
  /// of the opening balances stays on 00.
  WidgetHarness get balanceControl =>
      byId(WidgetHarness.kind, 'status:setup-balance.state');

  /// Lets the wizard call `setup.preview` for the edits made (it calls it
  /// [SetupWizardPage.previewDelay] after the last one) and show the response:
  /// the control of 00 and the values under the rows.
  Future<void> previewed() async {
    await tester.pump(SetupWizardPage.previewDelay);
    await settle();
  }

  /// The warning lines of the control of 00 (`status:setup-balance-warnings`):
  /// those of `setup.preview` for the rows and the row checks of the parts.
  List<String> get balanceWarnings =>
      byId(WidgetHarness.kind, 'status:setup-balance-warnings').texts;

  // ---- balances ---------------------------------------------------------

  /// The balance tab [name] (`setup-balances-<name>`): the strip of the tabs
  /// scrolls, so a tab past its edge is scrolled into view first, as the
  /// accountant does.
  Future<void> openBalanceTab(String name) async {
    final tab = byKey(WidgetHarness.kind, Key('setup-balances-$name'));
    await tab.ensureVisible();
    await tab.tap();
  }

  /// «Додати рядок» of the balance tab [name].
  ButtonHarness addBalanceRowButton(String name) =>
      byKey(ButtonHarness.kind, Key('setup-add-$name'));

  /// Clicks «Додати рядок» of the balance tab [name].
  Future<void> addBalanceRow(String name) => addBalanceRowButton(name).tap();

  /// The rows of the balance tab [name] (or `subaccounts` of «План
  /// рахунків»): Enter, Del, Ins as in a table part.
  DsFieldRowsHarness rows(String name) =>
      byKey(DsFieldRowsHarness.kind, Key('setup-rows-$name'));

  /// The field [field] of the first row of the balance tab [tab]
  /// (`setup-balances.<tab>.<uid>.<field>`: the row's uid is generated).
  TextFieldHarness balanceField(String tab, String field) {
    bool matches(Widget w) => switch (w.key) {
      ValueKey<String>(:final value) =>
        value.startsWith('setup-balances.$tab.') && value.endsWith('.$field'),
      _ => false,
    };
    return child(
      TextFieldHarness.kind,
      firstOf(inside(find.byWidgetPredicate(matches))),
      '«$field» рядка залишків «$tab»',
    );
  }

  /// The list [field] of the balance row [uid] (`setup-row.<uid>.<field>`:
  /// «Вид» of a money row).
  DsDropdownHarness rowChoice(String uid, String field) =>
      byKey(DsDropdownHarness.kind, Key('setup-row.$uid.$field'));

  /// «Банківський рахунок» of the money row [uid]: a row of the bank accounts
  /// table of «Реквізити».
  DsDropdownHarness bankAccountOf(String uid) =>
      byKey(DsDropdownHarness.kind, Key('setup-balances.cash.$uid.account'));

  /// «Шаблон XLSX» of the tab «З BAS / 1С».
  ButtonHarness get basTemplateButton =>
      byKey(ButtonHarness.kind, const Key('setup-bas-template'));

  /// «Структура файлів» of the tab «З BAS / 1С»: the help of the migration.
  ButtonHarness get basStructureButton =>
      byKey(ButtonHarness.kind, const Key('setup-bas-structure'));

  /// The tables of «Реквізити»: «Банківські рахунки» and «Види діяльності».
  CatalogTablesHarness get tables => first(CatalogTablesHarness.kind);

  /// «Перевірте дані» of the step «Підсумок»: label → value.
  KeyValueListHarness get summary => first(KeyValueListHarness.kind);

  /// The value of the pair `status:setup-summary.<name>` of «Підсумок»
  /// (`fullName`, `code`, `start`…).
  String summaryValue(String name) => summary.valueById(name);

  /// The entries of «Введення залишків» on «Підсумок»
  /// (`grid:setup-entries`).
  SimpleTableHarness get entries =>
      byId(SimpleTableHarness.kind, 'grid:setup-entries');

  /// The cell `grid:setup-entries/<row>/<column>` (`dr`, `cr`, `amount`,
  /// `content`).
  String entryCell(int row, String column) => entries.cellById(row, column);

  /// The tab strip of «Залишки».
  AppTabBarHarness get balanceTabs => first(AppTabBarHarness.kind);

  /// The text box `table:<tab>/<row>/field:<field>` of a row of the
  /// balances (or of `subaccounts`).
  TextFieldHarness rowField(String tab, int row, String field) =>
      byId(TextFieldHarness.kind, 'table:$tab/$row/field:$field');

  /// The list `table:<tab>/<row>/field:<field>` of a row of the balances
  /// (a field of a card the server describes as a list: «Вид» of a party).
  DsDropdownHarness rowList(String tab, int row, String field) =>
      byId(DsDropdownHarness.kind, 'table:$tab/$row/field:$field');

  /// The check box `table:<tab>/<row>/field:<field>` of a row of the
  /// balances («Вхідну ПН зареєстровано», «Платник ПДВ»).
  DsCheckboxHarness rowCheck(String tab, int row, String field) =>
      byId(DsCheckboxHarness.kind, 'table:$tab/$row/field:$field');

  /// Whether the row [row] of the balance tab [tab] has the field [field]
  /// (`table:<tab>/<row>/field:<field>`).
  bool hasRowField(String tab, int row, String field) =>
      hasId('table:$tab/$row/field:$field');

  /// The entries the server posted, shown by the result of the creation
  /// (`grid:setup-posted`).
  SimpleTableHarness get postedEntries =>
      screen.byId(SimpleTableHarness.kind, 'grid:setup-posted');

  /// The lines of `status:<id>` under the step: `setup-errors` (why «Далі»
  /// refused), `setup-warnings`, `setup-server-errors`.
  List<String> messages(String id) =>
      byId(WidgetHarness.kind, 'status:$id').texts;

  /// The line [index] of the errors under «Залишки» or on «Підсумок», which
  /// opens the field it is about (`action:setup-open-error-<index>`).
  ButtonHarness errorLink(int index) =>
      byKey(ButtonHarness.kind, Key('setup-open-error-$index'));

  /// The creation result (`setup-result`), shown in the overlay.
  AppDialogHarness get resultDialog =>
      screen.byKey(AppDialogHarness.kind, const Key('setup-result'));

  /// «Закрити» of the result.
  Future<void> closeResult() =>
      screen.button(const Key('setup-result-close')).tap();
}
