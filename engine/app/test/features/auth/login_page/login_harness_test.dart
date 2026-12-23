// Tests the login page through its library harness.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets('login: the users, the password, «Увійти»', (tester) async {
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(tester, rpc);
    expect(app.location, startsWith('/login'));
    final login = app.login;
    expect(login, showsText('Олег Петренко'));
    // Анна has no password yet: she is asked to set one.
    expect(login.setPasswordNotice, isShown);
    await login.user(olegId).tap();
    await login.password.enterText('wrong');
    await login.submitButton.tap();
    expect(login, showsText('Неправильний пароль'));
    await login.logIn(olegId, 'secret1');
    expect(rpc.lastParams('auth.login')['password'], 'secret1');
    expect(app.location, '/');
  });
}
