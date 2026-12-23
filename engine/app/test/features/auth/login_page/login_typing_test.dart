// Tests that a password typed immediately after a user is chosen in «Хто ви?»
// is not lost.
//
// A click on a user (or ↓ / ↑ in the list) builds a new password form for that
// user, and its field takes the keyboard only after the frame. On the web with
// the semantics tree on (the driver, a screen reader) the browser's text input
// becomes the field's a frame or two later still, so the keys in between would
// reach nothing and «demo» would become «emo» or nothing at all (the driver's
// `typeRaw` without a gap). On the desktop the click takes the keyboard out of
// the old field immediately, and the keys typed before the new field has it
// would go nowhere too.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../bases/bases_manager/bases_manager_harness.dart';

/// A computer: the tests run in [_linux] (a click outside a text field takes
/// the keyboard out of it immediately). [web] means a browser with the
/// semantics tree on: no text input of the page has the DOM focus yet, so the
/// browser types nothing for a key by itself; otherwise it is the desktop
/// client, which types every key the client leaves into the field with the
/// keyboard. The variant around the body sets and resets Linux, also when an
/// expectation fails (a reset in `addTearDown` comes after the check of the
/// debug variables, which then fails the test on its own).
final _linux = TargetPlatformVariant.only(TargetPlatform.linux);

void _platform({required bool web}) {
  refKeepsTypedKeys = web;
  addTearDown(() => refKeepsTypedKeys = kIsWeb);
  final hasFocus = browserTextFieldHasFocus;
  browserTextFieldHasFocus = () => !web;
  addTearDown(() => browserTextFieldHasFocus = hasFocus);
}

void main() {
  for (final web in [true, false]) {
    final where = web ? 'the web' : 'the desktop';

    testWidgets('$where: a click on a person and the password at once — '
        'every key is in the password, Enter signs in', (tester) async {
      _platform(web: web);
      final rpc = withAuth(standardRpc());
      final app = await pumpApp(tester, rpc);
      final login = app.login;
      // Анна (no password) is offered, her new password has the keyboard.
      expect(login.offeredUser, annaId);
      await login.user(olegId).tapWithoutSettle();
      await login.keys.typeAsTheBrowserAtOnce('secret1⏎');
      expect(rpc.lastParams('auth.login'), {
        'baseId': baseId,
        'userId': olegId,
        'password': 'secret1',
      });
      expect(app.location, '/');
    }, variant: _linux);

    testWidgets('$where: ↓ in the password and the password at once — '
        'every key is in the password of the next person', (tester) async {
      _platform(web: web);
      final rpc = withAuth(standardRpc());
      final app = await pumpApp(tester, rpc);
      final login = app.login;
      expect(login.password.hasFocus, isTrue);
      await login.keys.send(LogicalKeyboardKey.arrowDown);
      await login.keys.typeAsTheBrowserAtOnce('secret1');
      expect(login.offeredUser, olegId);
      expect(login.password.hasFocus, isTrue);
      expect(login.password.text, 'secret1');
      await login.keys.enter();
      expect(rpc.lastParams('auth.login')['password'], 'secret1');
    }, variant: _linux);
  }

  testWidgets('the web: ↓ ↓ ↑ at once in the list goes person by person, '
      'the password typed after them is the last one\'s', (tester) async {
    _platform(web: true);
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    expect(login.offeredUser, annaId);
    await login.keys.send(LogicalKeyboardKey.arrowDown);
    await login.keys.send(LogicalKeyboardKey.arrowDown);
    await login.keys.send(LogicalKeyboardKey.arrowUp);
    await login.keys.typeAsTheBrowserAtOnce('secret1');
    // Анна, Олег (the last one: ↓ stays), Анна.
    expect(login.offeredUser, annaId);
    expect(login.password.text, 'secret1');
    expect(login.repeat.text, '');
  }, variant: _linux);

  testWidgets('the web: a click on a person and the keys at once, when the '
      'person has no field to type into — nothing is typed anywhere', (
    tester,
  ) async {
    _platform(web: true);
    final rpc = withAuth(standardRpc());
    rpc.on(
      'auth.user.list',
      (_) => <String, Object?>{
        'base': {'id': baseId, 'name': 'ТОВ «Приклад Трейд»'},
        'needsFirstUser': false,
        'canSetFirstPassword': false,
        'users': [
          userJson(olegId, 'Олег Петренко', hasPassword: true),
          userJson(annaId, 'Анна Коваль', position: 'головний бухгалтер'),
        ],
      },
    );
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    expect(login.offeredUser, olegId);
    await login.user(annaId).tapWithoutSettle();
    await login.keys.typeAsTheBrowserAtOnce('secret1');
    expect(login.offeredUser, annaId);
    expect(login.adminSetsPasswordNotice, isShown);
    expect(login.password, isNotShown);
    // Back to Олег: his password is empty, and nothing typed for Анна went into
    // it.
    await login.user(olegId).tap();
    expect(login.password.text, '');
  }, variant: _linux);

  testWidgets(
    'the web: «Керування базами…», Enter on the base and the password at '
    'once — every key is in the password of its login form',
    (tester) async {
      _platform(web: true);
      final rpc = withAuth(standardRpc());
      final app = await pumpApp(tester, rpc);
      final login = app.login;
      await login.openBases();
      final list = app.screen.first(BasesManagerHarness.kind);
      expect(login.submitButton, isNotShown);
      await list.keys.send(LogicalKeyboardKey.enter);
      await list.keys.typeAsTheBrowserAtOnce('secret9');
      expect(login.password.hasFocus, isTrue);
      expect(login.password.text, 'secret9');
    },
    variant: _linux,
  );

  // `EnterSubmits` wraps only a form of one field. The two fields of a user
  // without a password, «Новий пароль» and «Повтор пароля», keep the action
  // «Далі»: the action of a phone's screen keyboard goes on to «Повтор пароля».
  // If it signed in instead, «Паролі не збігаються» would appear under an empty
  // repeat (field_editor.dart: «a dialog of several fields does not put it»).
  // The key Enter signs in from either field, through the «Хто ви?» handler.
  testWidgets('a person without a password: the action of the keyboard in '
      '«Новий пароль» goes on to «Повтор пароля», it does not sign in', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    expect(login.offeredUser, annaId);
    await login.password.commitText('secret1');
    expect(login.repeat.hasFocus, isTrue);
    expect(login.repeat.errorText, isNull);
    expect(rpc.count('auth.password.set'), 0);
  });

  // The form of two fields keeps the action «Далі»: an Enter typed immediately
  // after choosing the user goes on to «Повтор пароля» with the password typed;
  // it does not sign in with an empty repeat.
  testWidgets('the web: a click on a person without a password and '
      '«secret9⏎» at once — the new password typed, the keyboard in «Повтор '
      'пароля»', (tester) async {
    _platform(web: true);
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    await login.keys.arrowDown();
    expect(login.offeredUser, olegId);
    await login.user(annaId).tapWithoutSettle();
    await login.keys.typeAsTheBrowserAtOnce('secret9⏎');
    expect(login.offeredUser, annaId);
    expect(login.password.text, 'secret9');
    expect(login.repeat.hasFocus, isTrue);
    expect(login.repeat.errorText, isNull);
    expect(rpc.count('auth.password.set'), 0);
  }, variant: _linux);
}
