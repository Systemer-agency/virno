// Harness of the first start (`FirstRunWizard`), also «Створити базу…» of
// «Керування базами»: the steps one after another (the password of the program
// administrator, a ready-made company or one's own, which one, who works in it)
// and the screen of the database being created.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/bases/first_run_wizard/first_run_choices.dart';
import 'package:oblik/features/bases/first_run_wizard/first_run_fields.dart';
import 'package:oblik/features/bases/first_run_wizard/first_run_wizard.dart';

import '../../../harness_core/harness.dart';
import '../base_dialogs/base_dialogs_harness.dart';

export '../base_dialogs/base_dialogs_harness.dart';

class FirstRunWizardHarness extends Harness {
  FirstRunWizardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FirstRunWizardHarness>(
    'перший запуск',
    _isWizard,
    FirstRunWizardHarness.new,
  );

  static bool _isWizard(Widget w) => w is FirstRunWizard;

  static const _frameKind = HarnessKind<WidgetHarness>(
    'крок першого запуску',
    _isFrame,
    WidgetHarness.new,
  );

  static bool _isFrame(Widget w) => w is FirstRunFrame;

  FirstRunFrame get _frame => single(_frameKind).widgetAs<FirstRunFrame>();

  /// The step on screen: «admin», «start», «demo», «own», «user», or «making»
  /// while the database is being created.
  String get step => (_frame.key! as ValueKey<String>).value.replaceFirst(
    'first-run-step-',
    '',
  );

  /// The question of the step.
  String get title => _frame.title;

  /// «Крок 2 з 4», «Нова база · Крок 1 з 3».
  WidgetHarness get counter =>
      byKey(WidgetHarness.kind, const Key('first-run-counter'));

  // --- the program administrator's password --------------------------------

  /// «Пароль адміністратора програми» and, for the first one, its repeat.
  FieldHarness get adminPassword => field('adminPassword');
  FieldHarness get adminRepeat => field('adminRepeat');

  /// «Запишіть цей пароль…» or how to set a forgotten one.
  NoticeBannerHarness get adminNote =>
      byKey(NoticeBannerHarness.kind, const Key('first-run-admin-note'));

  // --- «З чого почнемо?» ----------------------------------------------------

  /// «Спробувати на готовій компанії».
  WidgetHarness get demoCard =>
      byKey(WidgetHarness.kind, const Key('first-run-demo'));

  /// «Почати облік своєї компанії».
  WidgetHarness get ownCard =>
      byKey(WidgetHarness.kind, const Key('first-run-own'));

  /// Why no database can be created here (the password of the program
  /// administrator is not set, and nobody here sets it).
  NoticeBannerHarness get refusal =>
      byKey(NoticeBannerHarness.kind, const Key('first-run-refusal'));

  /// «Що вміє програма» in the foot of the cards: the help before the login.
  ButtonHarness get helpButton => button(const Key('first-run-help'));

  /// Where the databases are stored.
  WidgetHarness get dataDir =>
      byKey(WidgetHarness.kind, const Key('first-run-data-dir'));

  Future<void> startDemo() => demoCard.tap();
  Future<void> startOwn() => ownCard.tap();

  // --- a ready company ------------------------------------------------------

  static const _companiesKind = HarnessKind<WidgetHarness>(
    'готові компанії',
    _isCompanies,
    WidgetHarness.new,
  );

  static bool _isCompanies(Widget w) => w is FirstRunCompanies;

  /// The card of the ready-made company [code].
  WidgetHarness company(String code) =>
      byKey(WidgetHarness.kind, Key('first-run-company-$code'));

  Future<void> chooseCompany(String code) => company(code).tap();

  /// The code of the currently chosen company.
  String? get chosenCompany =>
      single(_companiesKind).widgetAs<FirstRunCompanies>().chosen;

  /// «Більше налаштувань»: the volume, the year, the database name.
  ButtonHarness get moreButton => button(const Key('first-run-more'));

  Future<void> openMore() async {
    await moreButton.ensureVisible();
    await moreButton.tap();
  }

  DemoDataOptionsHarness get options => first(DemoDataOptionsHarness.kind);

  /// What applies while «Більше налаштувань» is closed: the volume or the year,
  /// and the name of the database.
  String get moreSummary => byKey(
    WidgetHarness.kind,
    const Key('first-run-more-summary'),
  ).texts.join(' ');

  /// «Назва бази» of a ready-made company; empty means the name the template
  /// offers (its hint).
  FieldHarness get baseName => field('baseName');

  // --- one's own company ----------------------------------------------------

  /// «Назва компанії».
  FieldHarness get companyName => field('company');

  // --- the first user -------------------------------------------------------

  /// «Ваше ім'я».
  FieldHarness get userName => field('name');

  /// «Ваш пароль для входу».
  FieldHarness get userPassword => field('password');

  /// «Повтор пароля».
  FieldHarness get userRepeat => field('repeat');

  /// Whether a field of the wizard takes the keyboard while [act] runs,
  /// including a field of a screen that is leaving, under the new page.
  Future<bool> fieldTakesKeyboardDuring(Future<void> Function() act) async {
    var taken = false;
    void look() {
      final at = FocusManager.instance.primaryFocus?.context;
      if (at?.findAncestorWidgetOfExactType<FirstRunFields>() != null) {
        taken = true;
      }
    }

    FocusManager.instance.addListener(look);
    try {
      await act();
    } finally {
      FocusManager.instance.removeListener(look);
    }
    return taken;
  }

  /// What the password on the last step is for and where a forgotten one is
  /// reset.
  WidgetHarness get userNote =>
      byKey(WidgetHarness.kind, const Key('first-run-user-note'));

  // --- the buttons ----------------------------------------------------------

  /// «Базу не створено»: the reason that is about no field.
  NoticeBannerHarness get failure =>
      byKey(NoticeBannerHarness.kind, const Key('first-run-failure'));

  /// «Далі» (Enter).
  ButtonHarness get nextButton => button(const Key('action-next'));

  /// «Створити базу і ввійти» of the last step.
  ButtonHarness get createButton => button(const Key('action-create'));

  /// «Назад» (Esc).
  ButtonHarness get backButton => button(const Key('action-back'));

  Future<void> next() => nextButton.tap();
  Future<void> back() => backButton.tap();
  Future<void> create() => createButton.tap();

  /// The administrator step: the new password twice, then «Далі».
  Future<void> setAdminPassword(String password) async {
    await adminPassword.enterText(password);
    await adminRepeat.enterText(password);
    await next();
  }

  /// «Спробувати на готовій компанії» → «Більше налаштувань» open.
  Future<void> openDemoOptions() async {
    await startDemo();
    await openMore();
  }

  /// «Почати облік своєї компанії» → the name → «Далі».
  Future<void> nameOwnCompany(String name) async {
    await startOwn();
    await companyName.enterText(name);
    await next();
  }

  /// The last step of a server with users: the name and the password.
  Future<void> fillUser(String name, String password) async {
    await userName.enterText(name);
    await userPassword.enterText(password);
    await userRepeat.enterText(password);
  }
}
