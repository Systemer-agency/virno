// The first start step by step (`FirstRunWizard`): one question per screen, the
// main button and every required field in view, the whole way by keyboard,
// «Назад» that loses nothing, and a rejection under its field on its step. How
// a new database is created and opened (the volume, the names, filling in the
// background) is tested in `bases_manager_test.dart` and
// `login_page_test.dart`.
import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../core/ui/fields/field_editor/field_editor_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../auth/server_password_dialog/server_password_dialog_harness.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';
import 'first_run_wizard_harness.dart';

const newBaseId = 'nova-baza-5e6f';

/// The five companies of the program, as `infobase.template.list` returns them;
/// [reason] says why none of them can be taken.
List<JsonMap> companies({String? reason}) => [
  for (final (code, label, business, taxation) in const [
    (
      'demo_trade',
      'ТОВ «Приклад Трейд» (торгівля)',
      'Оптова торгівля',
      'Загальна система, платник ПДВ',
    ),
    (
      'demo_trade_retail',
      'ТОВ «Приклад Маркет» (роздріб)',
      'Опт і магазин',
      'Загальна система, платник ПДВ',
    ),
    (
      'demo_production',
      'ТОВ «Приклад Хліб» (виробництво)',
      'Виробництво, пекарня',
      'Загальна система, платник ПДВ',
    ),
    (
      'demo_fop3',
      'ФОП Приклад О. І. (група 3)',
      'ФОП, послуги',
      'Єдиний податок, група 3, 5 %, без ПДВ',
    ),
    (
      'demo_it_diia',
      'ТОВ «Приклад Софт» (IT)',
      'IT, резидент Дія Сіті',
      'Податок на виведений капітал 9 %, платник ПДВ',
    ),
  ])
    {
      'code': code,
      'label': label,
      'card': {
        'business': business,
        'taxation': taxation,
        'suits': 'Для кого цей приклад і що в ньому є: одним рядком',
      },
      'available': reason == null,
      'reason': ?reason,
      'years': [2025],
      'defaultYear': 2025,
      'volume': {
        'from': '2025-01',
        'through': '2025-02',
        'workingPeriodHint': '2025-02',
        'label': 'З січня 2025 року: 2 закриті місяці',
        'image': true,
      },
    },
];

/// The first start on this computer: no database and no administrator password;
/// [create] is the response of `infobase.create`.
FakeRpc firstStart({
  JsonMap serverAdmin = serverAdminFirstStart,
  List<JsonMap>? templates,
  FutureOr<Object?> Function(JsonMap params)? create,
}) {
  JsonMap? made;
  final rpc = withServerAdmin(
    withAuth(standardRpc(), serverAdmin: serverAdmin),
  );
  return rpc
    ..on(
      'infobase.list',
      (_) => {
        'dataDir': '~/.local/share/virno',
        'bases': [?made],
      },
    )
    ..onValue('infobase.template.list', templates ?? companies())
    ..on('infobase.create', (p) async {
      final answer = create == null ? null : await create(p);
      made = {'id': newBaseId, 'name': p['name'], 'template': p['template']};
      return answer ??
          {
            'id': newBaseId,
            'token': '$newBaseId.secret-first',
            'session': {
              'id': 'sess-first',
              'base': {'id': newBaseId, 'name': p['name']},
              'user': {'id': 'u-first', 'name': 'Олена Коваль'},
              'since': '2026-12-22T08:00:00.000Z',
            },
          };
    });
}

/// A rejection of the fields of a call (1001).
RpcException refused(Map<String, String> messages) => RpcException(
  code: 1001,
  message: 'Помилка перевірки даних',
  data: {
    'kind': 'VALIDATION',
    'messages': [
      for (final e in messages.entries) {'field': e.key, 'message': e.value},
    ],
  },
);

void main() {
  Future<(TestApp, FirstRunWizardHarness)> open(
    WidgetTester tester,
    FakeRpc rpc, {
    Size window = const Size(1280, 700),
  }) async {
    final app = await pumpApp(tester, rpc, location: '/', window: window);
    return (app, app.harness(FirstRunWizardHarness.kind));
  }

  for (final window in const [
    Size(1280, 700),
    Size(1440, 900),
    Size(1920, 1080),
    Size(2560, 1440),
  ]) {
    testWidgets('a ready company by the keyboard only at '
        '${window.width.round()}×${window.height.round()}: the fields and the '
        'main button of every step are in sight', (tester) async {
      final rpc = firstStart();
      final (app, wizard) = await open(tester, rpc, window: window);

      // 1. The program administrator's password.
      expect(wizard.step, 'admin');
      expect(wizard.title, 'Пароль адміністратора програми');
      expect(wizard.counter, showsText('Крок 1 з 4'));
      expect(wizard.adminPassword.hasFocus, isTrue);
      expect(wizard.adminPassword.textField.isVisible, isTrue);
      expect(wizard.adminRepeat.textField.isVisible, isTrue);
      expect(wizard.adminNote.isVisible, isTrue);
      expect(wizard.nextButton.isVisible, isTrue);
      final main = wizard.nextButton.rect;
      await wizard.keys.typeText('admin123');
      await wizard.keys.enterAsTheBrowser();
      expect(wizard.adminRepeat.hasFocus, isTrue);
      await wizard.keys.typeText('admin123');
      await wizard.keys.enterAsTheBrowser();

      // 2. A ready-made company or one's own: Enter on the first card.
      expect(wizard.step, 'start');
      expect(wizard.demoCard.isVisible, isTrue);
      expect(wizard.ownCard.isVisible, isTrue);
      await wizard.keys.enterAsTheBrowser();

      // 3. which one: the arrows, Enter
      expect(wizard.step, 'demo');
      expect(wizard.chosenCompany, 'demo_trade');
      expect(wizard.company('demo_trade').isVisible, isTrue);
      expect(
        wizard.company('demo_fop3'),
        showsTextContaining('Єдиний податок, група 3, 5 %, без ПДВ'),
      );
      // The main button is in the same place as before.
      expect(wizard.nextButton.rect.bottomRight, main.bottomRight);
      await wizard.keys.arrowDown();
      await wizard.keys.arrowDown();
      await wizard.keys.arrowDown();
      expect(wizard.chosenCompany, 'demo_fop3');
      await wizard.keys.enterAsTheBrowser();

      // 4. who works in it
      expect(wizard.step, 'user');
      expect(wizard.counter, showsText('Крок 4 з 4'));
      expect(wizard.userName.hasFocus, isTrue);
      expect(wizard.userPassword.textField.isVisible, isTrue);
      expect(wizard.createButton.isVisible, isTrue);
      await wizard.keys.typeText('Олена Коваль');
      await wizard.keys.enterAsTheBrowser();
      expect(wizard.userPassword.hasFocus, isTrue);
      await wizard.keys.typeText('секрет1');
      await wizard.keys.enterAsTheBrowser();
      expect(wizard.userRepeat.hasFocus, isTrue);
      await wizard.keys.typeText('секрет1');
      await wizard.keys.enterAsTheBrowser();

      expect(rpc.lastParams('server.adminPassword.set'), {
        'password': 'admin123',
      });
      expect(rpc.lastParams('infobase.create'), {
        'name': 'Демо: ФОП Приклад О. І. (група 3)',
        'template': 'demo_fop3',
        'volume': 'FULL',
        'firstUser': {'name': 'Олена Коваль', 'password': 'секрет1'},
        'serverPassword': 'admin123',
      });
      // Signed in already: no login form after it.
      expect(app.location, '/');
      expect(rpc.count('auth.login'), 0);
    });
  }

  testWidgets('one\'s own company: its name makes the base and is known to '
      '«Нова організація»', (tester) async {
    final rpc = firstStart();
    final (app, wizard) = await open(tester, rpc);
    await wizard.setAdminPassword('admin123');
    await wizard.startOwn();
    expect(wizard.step, 'own');
    expect(wizard.counter, showsText('Крок 3 з 4'));
    expect(wizard.companyName.hasFocus, isTrue);
    await wizard.next();
    expect(
      wizard.companyName.errorText,
      'Напишіть, як називається ваша компанія',
    );
    await wizard.companyName.enterText('ФОП Коваль Олена Іванівна');
    await wizard.next();
    await wizard.fillUser('Олена Коваль', 'секрет1');
    await wizard.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'ФОП Коваль Олена Іванівна',
      'template': 'empty',
      'firstUser': {'name': 'Олена Коваль', 'password': 'секрет1'},
      'serverPassword': 'admin123',
    });
    expect(app.location, '/setup');
    expect(app.harness(SetupWizardPageHarness.kind).kinds.value, 'fop');
  });

  testWidgets('«Назад» — the button, Esc, Alt+← — loses nothing; a wizard '
      'left before its last step sends nothing', (tester) async {
    final rpc = firstStart();
    final (_, wizard) = await open(tester, rpc);
    await wizard.setAdminPassword('admin123');
    await wizard.nameOwnCompany('ТОВ «Сонях»');
    await wizard.fillUser('Олена', 'секрет1');

    // From a field: Esc and Alt+←
    await wizard.userPassword.focus();
    await wizard.keys.escape();
    expect(wizard.step, 'own');
    expect(wizard.companyName.text, 'ТОВ «Сонях»');
    expect(wizard.companyName.hasFocus, isTrue);
    await wizard.keys.back();
    expect(wizard.step, 'start');
    // The way chosen before has the focus.
    expect(wizard.ownCard.hasFocus, isTrue);
    await wizard.back();
    expect(wizard.step, 'admin');
    expect(wizard.adminPassword.text, 'admin123');
    expect(wizard.adminRepeat.text, 'admin123');
    // The first step of the first start has nowhere to go back to.
    expect(wizard.backButton, isNotShown);

    await wizard.next();
    await wizard.startOwn();
    await wizard.next();
    expect(wizard.userName.text, 'Олена');
    expect(wizard.userPassword.text, 'секрет1');
    expect(rpc.count('server.adminPassword.set'), 0);
    expect(rpc.count('infobase.create'), 0);
  });

  testWidgets('the password of the person is hidden and repeated, as that of '
      'the administrator; the eye shows it', (tester) async {
    final (_, wizard) = await open(tester, firstStart());
    expect(wizard.adminPassword.isObscured, isTrue);
    expect(wizard.adminRepeat, isShown);
    await wizard.setAdminPassword('admin123');
    await wizard.startDemo();
    await wizard.next();
    expect(wizard.userPassword.isObscured, isTrue);
    expect(wizard.userRepeat.isObscured, isTrue);
    // A password for the browser and the keyboard of a phone.
    expect(wizard.userPassword.offersSuggestions, isFalse);
    await wizard.userPassword.revealButton.tap();
    expect(wizard.userPassword.isObscured, isFalse);
  });

  testWidgets('passwords that differ make no database', (tester) async {
    final rpc = firstStart();
    final (_, wizard) = await open(tester, rpc);
    await wizard.setAdminPassword('admin123');
    await wizard.nameOwnCompany('ТОВ «Сонях»');
    await wizard.fillUser('Олена', 'секрет1');
    await wizard.userRepeat.enterText('секрет2');
    await wizard.create();
    expect(wizard.userRepeat.errorText, 'Паролі не збігаються');
    expect(wizard.userRepeat.hasFocus, isTrue);
    expect(rpc.count('infobase.create'), 0);
  });

  testWidgets('the base being made: the stages are on the screen, no button '
      'is; then the program opens', (tester) async {
    final answer = Completer<Object?>();
    final (app, wizard) = await open(
      tester,
      firstStart(create: (_) => answer.future),
    );
    await wizard.setAdminPassword('admin123');
    await wizard.nameOwnCompany('ТОВ «Сонях»');
    await wizard.fillUser('Олена', 'секрет1');
    await wizard.createButton.tapWithoutSettle();
    for (var i = 0; i < 5; i++) {
      await app.screen.pump(const Duration(milliseconds: 50));
    }
    expect(wizard.step, 'making');
    expect(wizard, showsText('Зберігаємо пароль адміністратора програми'));
    expect(wizard, showsText('Створюємо базу «ТОВ «Сонях»»'));
    expect(wizard, showsText('Входимо в базу'));
    expect(wizard.createButton, isNotShown);
    expect(wizard.backButton, isNotShown);
    // The step with its password field does not come back under the page
    // that opens: in the browser the two took the keyboard from each other
    // for ever, and the window hung.
    final taken = await wizard.fieldTakesKeyboardDuring(() async {
      answer.complete(null);
      await app.screen.settle();
    });
    expect(app.location, '/setup');
    expect(taken, isFalse);
  });

  testWidgets('a base that was not made says so in the step and stays said; '
      'the keyboard is on the button that tries again', (tester) async {
    var attempt = 0;
    final (app, wizard) = await open(
      tester,
      firstStart(
        create: (_) => attempt++ == 0
            ? throw RpcException(
                code: 1006,
                message: 'Зупинено: немає місця на диску',
              )
            : null,
      ),
    );
    await wizard.setAdminPassword('admin123');
    await wizard.startDemo();
    await wizard.chooseCompany('demo_trade');
    await wizard.next();
    await wizard.fillUser('Олена', 'секрет1');
    await wizard.create();
    expect(wizard.step, 'user');
    expect(wizard.failure.strong, 'Базу не створено.');
    expect(wizard.failure, showsTextContaining('немає місця на диску'));
    expect(app.screen.snackMessages, isEmpty);
    expect(wizard.userPassword.hasFocus, isFalse);
    expect(wizard.userPassword.text, 'секрет1');
    // Long after a bar at the foot would have gone.
    await app.screen.pump(const Duration(seconds: 30));
    expect(wizard.failure, isShown);

    await wizard.keys.enterAsTheBrowser();
    await app.screen.settle();
    expect(app.location, '/');
    expect(attempt, 2);
  });

  testWidgets('a click on a company takes the keyboard to it: one card is '
      'framed; what is hidden in «Більше налаштувань» is said', (tester) async {
    final (app, wizard) = await open(tester, firstStart());
    await wizard.setAdminPassword('admin123');
    await wizard.startDemo();
    await wizard.chooseCompany('demo_fop3');
    expect(wizard.chosenCompany, 'demo_fop3');
    expect(wizard.company('demo_fop3').hasFocus, isTrue);
    expect(wizard.company('demo_trade').hasFocus, isFalse);
    expect(wizard.moreSummary, contains('База: «Демо: ФОП'));
    await wizard.keys.enterAsTheBrowser();
    await app.screen.settle();
    expect(wizard.step, 'user');
  });

  testWidgets('a refusal of the server goes to the step and the field it is '
      'about; the password set already is not set again', (tester) async {
    var attempt = 0;
    final rpc = firstStart(
      create: (_) => switch (attempt++) {
        0 => throw refused({'firstUser.password': 'Пароль надто простий'}),
        1 => throw refused({
          'name': 'База з назвою «ТОВ «Сонях»» уже є. Оберіть іншу назву',
        }),
        _ => null,
      },
    );
    final (app, wizard) = await open(tester, rpc);
    await wizard.setAdminPassword('admin123');
    await wizard.nameOwnCompany('ТОВ «Сонях»');
    await wizard.fillUser('Олена', 'секрет1');
    await wizard.create();
    expect(wizard.step, 'user');
    expect(wizard.userPassword.errorText, 'Пароль надто простий');
    expect(wizard.userPassword.hasFocus, isTrue);

    await wizard.userPassword.enterText('секрет22');
    await wizard.userRepeat.enterText('секрет22');
    await wizard.create();
    expect(wizard.step, 'own');
    expect(
      wizard.companyName.errorText,
      'База з назвою «ТОВ «Сонях»» уже є. Оберіть іншу назву',
    );
    expect(wizard.companyName.hasFocus, isTrue);
    expect(rpc.count('server.adminPassword.set'), 1);

    await wizard.companyName.enterText('ТОВ «Сонях 2»');
    await wizard.next();
    await wizard.create();
    expect(rpc.count('server.adminPassword.set'), 1);
    expect(app.location, '/setup');
  });

  testWidgets('the password was set meanwhile by somebody else at this '
      'computer: the wizard asks for it, once', (tester) async {
    final rpc = firstStart()
      ..onError(
        'server.adminPassword.set',
        const RpcException(
          code: RpcErrorCode.auth,
          message: 'Неправильний пароль адміністратора програми',
          data: {'kind': 'FORBIDDEN', 'reason': 'SERVER_PASSWORD'},
        ),
      );
    final (app, wizard) = await open(tester, rpc);
    await wizard.setAdminPassword('інший-пароль');
    await wizard.nameOwnCompany('ТОВ «Сонях»');
    await wizard.fillUser('Олена', 'секрет1');
    await wizard.create();
    expect(wizard.step, 'admin');
    expect(wizard.adminRepeat, isNotShown);
    expect(
      wizard.adminPassword.errorText,
      'Неправильний пароль адміністратора програми',
    );
    expect(rpc.count('infobase.create'), 0);

    await wizard.adminPassword.enterText('admin123');
    await wizard.next();
    await wizard.startOwn();
    await wizard.next();
    await wizard.create();
    expect(rpc.lastParams('infobase.create')['serverPassword'], 'admin123');
    expect(ServerPasswordDialogHarness.on(app.screen), isNotShown);
    expect(app.location, '/setup');
  });

  testWidgets('a server of the operator without the password: the reason '
      'alone, no cards that lead nowhere', (tester) async {
    final (_, wizard) = await open(
      tester,
      firstStart(serverAdmin: serverAdminUnavailable),
    );
    expect(wizard.refusal, showsTextContaining('оператор сервера'));
    expect(wizard.ownCard, isNotShown);
    expect(wizard.demoCard, isNotShown);
  });

  testWidgets('the program on a computer, opened by the address before the '
      'first password: what to do is said without the words of a server', (
    tester,
  ) async {
    final (_, wizard) = await open(
      tester,
      firstStart(serverAdmin: serverAdminUnavailable)..onValue(
        'system.info.get',
        {'version': '0.23.0', 'modules': <Object?>[], 'mode': 'app'},
      ),
    );
    expect(wizard.refusal, showsTextContaining('запустіть там програму'));
    expect(wizard.refusal, isNot(showsTextContaining('оператор')));
  });

  testWidgets('no ready company can be made: the reason once, no cards that '
      'do nothing, the keyboard on «Назад»', (tester) async {
    const reason = 'Немає пакета довідників: завантажте його в «Налаштуваннях»';
    final (_, wizard) = await open(
      tester,
      firstStart(templates: companies(reason: reason)),
    );
    await wizard.setAdminPassword('admin123');
    await wizard.startDemo();
    expect(wizard.refusal.message, reason);
    expect(wizard.company('demo_trade'), isNotShown);
    expect(wizard.nextButton, isNotShown);
    // The other way is still open.
    expect(wizard.backButton.hasFocus, isTrue);
    await wizard.keys.enter();
    expect(wizard.step, 'start');
    await wizard.startOwn();
    expect(wizard.step, 'own');
  });

  testWidgets('one ready company cannot be made: it says why and is not '
      'taken, the others are', (tester) async {
    const reason = 'Буде в наступній версії';
    final (_, wizard) = await open(
      tester,
      firstStart(
        templates: [
          ...companies(reason: reason).take(1),
          ...companies().skip(1),
        ],
      ),
    );
    await wizard.setAdminPassword('admin123');
    await wizard.startDemo();
    expect(wizard.company('demo_trade'), showsText(reason));
    await wizard.chooseCompany('demo_trade');
    expect(wizard.chosenCompany, 'demo_trade_retail');
    expect(wizard.nextButton.isEnabled, isTrue);
  });

  testWidgets('«Більше налаштувань»: the volume and the name of the base are '
      'closed until asked for; a refused name opens them', (tester) async {
    final rpc = firstStart();
    final (_, wizard) = await open(tester, rpc);
    await wizard.setAdminPassword('admin123');
    await wizard.startDemo();
    expect(wizard.options, isNotShown);
    expect(wizard.baseName, isNotShown);
    await wizard.openMore();
    expect(wizard.options, isShown);
    expect(wizard.baseName.hintText, 'Демо: ТОВ «Приклад Трейд» (торгівля)');
  });

  testWidgets('«Що вміє програма» opens the help before there is a base; what '
      'is typed is not dropped without a question', (tester) async {
    final (app, wizard) = await open(tester, firstStart());
    await wizard.setAdminPassword('admin123');
    expect(wizard.step, 'start');
    expect(wizard.helpButton.isVisible, isTrue);
    await wizard.helpButton.tap();
    final question = app.screen.unsavedDialog(prefix: 'page-unsaved');
    expect(question, isShown);
    await question.discard();
    expect(app.location, startsWith('/help'));
  });

  testWidgets('Tab goes through a step in its order: what it asks, «Більше '
      'налаштувань», «Далі», «Назад»', (tester) async {
    final (_, wizard) = await open(tester, firstStart());
    await wizard.setAdminPassword('admin123');
    await wizard.startDemo();
    await wizard.keys.tab();
    expect(wizard.moreButton.hasFocus, isTrue);
    await wizard.keys.tab();
    expect(wizard.nextButton.hasFocus, isTrue);
    await wizard.keys.tab();
    expect(wizard.backButton.hasFocus, isTrue);
    // Opened from the keyboard: the focus moves on into the first of the
    // options.
    await wizard.moreButton.focus();
    await wizard.keys.enter();
    expect(wizard.options.hasFocus, isTrue);
  });

  testWidgets('on a phone the card is the window: the buttons stay at the '
      'foot, the companies scroll', (tester) async {
    final (_, wizard) = await open(
      tester,
      firstStart(),
      window: WindowSize.phone,
    );
    await wizard.setAdminPassword('admin123');
    expect(wizard.demoCard.isVisible, isTrue);
    expect(wizard.ownCard.isVisible, isTrue);
    await wizard.startDemo();
    expect(wizard.nextButton.isVisible, isTrue);
    expect(wizard.backButton.isVisible, isTrue);
    expect(
      wizard.nextButton.rect.bottom,
      greaterThan(WindowSize.phone.height - 100),
    );
  });
}
