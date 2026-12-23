// Checks the «Ролі» tab of «Користувачі»: the system and custom roles of the
// database with their kind and users; the columns sort, and «Код» appears only
// with «Показувати технічні коди»; the list of users shows the roles of each
// person. The editor commands (Ins, F9, F2, Del) belong to Enterprise (tested
// in the package of that edition).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_auth.dart';
import '../../../../support/test_app.dart';
import '../../access_fixtures.dart';
import '../users_page_harness.dart';

FakeRpc _rpc() => withAccess(standardRpc())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'user.list',
    (_) => [userJson(annaId, 'Анна Коваль'), userJson(olegId, 'Олег Петренко')],
  )
  ..onValue('session.list', const <JsonMap>[]);

const _roles = '${AppRoutes.adminUsers}?tab=roles';

void main() {
  testWidgets('the roles: kind, users, description; the columns sort', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: _roles);
    final roles = app.harness(RolesViewHarness.kind);
    // No service codes without «Показувати технічні коди».
    expect(roles.table.columns, ['Назва', 'Вид', 'Користувачів', 'Опис']);
    expect(roles.table.columnTexts('Назва'), [
      'Адміністратор',
      'Касир',
      'Казначей',
    ]);
    expect(roles.table.columnTexts('Вид'), [
      'системна',
      'копія «Казначей»',
      'системна',
    ]);
    expect(roles.table.columnTexts('Користувачів'), ['1', '1', '']);

    await roles.table.sortBy('Назва');
    expect(roles.table.columnTexts('Назва'), [
      'Адміністратор',
      'Казначей',
      'Касир',
    ]);
    // The role editor belongs to Enterprise; the open program lists the roles.
    expect(roles.list.actions.labels, ['Історія змін']);
  });

  testWidgets('the column «Код» with «Показувати технічні коди»', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: _roles,
      store: const {'session.period': '2026-03', 'ui.showTechCodes': 'true'},
    );
    final roles = app.harness(RolesViewHarness.kind);
    expect(roles.table.columns, [
      'Назва',
      'Вид',
      'Користувачів',
      'Опис',
      'Код',
    ]);
    expect(roles.table.columnTexts('Код'), [
      'administrator',
      'cashier',
      'treasurer',
    ]);
  });

  testWidgets('the open program has no editor of the roles: Ins, F9, Del '
      'do nothing, the list is to read', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: _roles);
    final roles = app.harness(RolesViewHarness.kind);
    await roles.selectRole('Касир');
    await roles.keys.insertRow();
    await roles.press(LogicalKeyboardKey.f9);
    await roles.keys.deleteRow();
    expect(app.location, _roles);
    expect(rpc.count('access.role.copy'), 0);
    expect(rpc.count('access.role.markDeleted'), 0);
  });

  testWidgets('«Користувачі» shows the roles of each person and «Права '
      'користувача…»', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: AppRoutes.adminUsers);
    final page = app.harness(UsersPageHarness.kind);
    expect(page.users.table.columnTexts('Ролі'), ['Адміністратор', 'Касир']);
    expect(page.users.rightsButton.isEnabled, isTrue);
  });
}
