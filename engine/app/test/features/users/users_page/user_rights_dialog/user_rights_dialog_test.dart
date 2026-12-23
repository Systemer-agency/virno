// Checks «Права користувача»: what a user may do and why,
// `access.effective.get {user}` as a «Право» / «Чому» table with the server's
// reasons, the user's roles above it and «усі права» for a role with `*`; the
// search narrows the table, ↓ goes from it into the table; Esc closes.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/typed_ahead.dart';
import 'package:oblik/features/users/users_page/user_rights_dialog/user_rights_dialog.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures_auth.dart';
import '../../access_fixtures.dart';
import 'user_rights_dialog_harness.dart';

Future<(DialogAnswer<void>, UserRightsDialogHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc,
  String id,
  String name,
) async {
  final answer = await openDialog<void>(
    tester,
    (c) => showAppDialog<void>(
      c,
      builder: (_) => UserRightsDialog(userId: id, userName: name),
    ),
    rpc: rpc,
  );
  return (answer, ScreenHarness(tester).first(UserRightsDialogHarness.kind));
}

void main() {
  testWidgets('a narrow role: each permission with «через роль … → …»; the '
      'search narrows; Esc closes', (tester) async {
    final rpc = withAccess(FakeRpc());
    final (answer, dialog) = await _open(tester, rpc, olegId, 'Олег Петренко');
    expect(rpc.lastParams('access.effective.get'), {'user': olegId});
    expect(dialog.title, 'Права користувача «Олег Петренко»');
    expect(dialog.roles, 'Ролі: Касир · прав: 2');
    expect(dialog.allBanner.exists, isFalse);
    expect(dialog.table.columns, ['Право', 'Чому']);
    expect(dialog.table.columnTexts('Чому'), [
      'через роль «Касир» → «Банк і каса: робота»',
      'через роль «Касир» → «Банк і каса: робота»',
    ]);
    // The keyboard is in the search; ↓ moves into the table.
    expect(dialog.search.hasFocus, isTrue);

    await dialog.search.search('провед');
    expect(dialog.table.columnTexts('Право'), [
      'Проведення: Списання з рахунку',
    ]);
    await dialog.press(LogicalKeyboardKey.arrowDown);
    expect(dialog.table.hasFocus, isTrue);
    await dialog.search.search('нема');
    expect(dialog.table.emptyText, 'Не знайдено прав «нема»');

    await dialog.press(LogicalKeyboardKey.escape);
    expect(answer.closed, isTrue);
  });

  testWidgets('from the table: a letter goes to the search, Esc closes', (
    tester,
  ) async {
    final rpc = withAccess(FakeRpc());
    final (answer, dialog) = await _open(tester, rpc, olegId, 'Олег Петренко');
    await dialog.press(LogicalKeyboardKey.arrowDown);
    expect(dialog.table.hasFocus, isTrue);
    await dialog.typeKeys('п');
    expect(dialog.search.text, 'п');
    expect(dialog.search.hasFocus, isTrue);
    await dialog.press(LogicalKeyboardKey.arrowDown);
    expect(dialog.table.hasFocus, isTrue);
    await dialog.press(LogicalKeyboardKey.escape);
    expect(answer.closed, isTrue);
  });

  testWidgets('a role with every permission says so', (tester) async {
    final rpc = withAccess(FakeRpc());
    final (_, dialog) = await _open(tester, rpc, annaId, 'Анна Коваль');
    expect(dialog.roles, 'Ролі: Адміністратор · прав: 1');
    expect(dialog.allBanner.exists, isTrue);
    expect(dialog.table.columnTexts('Чому'), [
      'через роль «Адміністратор» → Усі права',
    ]);
  });

  testWidgets('no roles: the dialog says what the person sees', (tester) async {
    final rpc = withAccess(FakeRpc())
      ..on(
        'access.effective.get',
        (_) => effectiveJson(olegId, 'Олег Петренко'),
      );
    final (_, dialog) = await _open(tester, rpc, olegId, 'Олег Петренко');
    expect(dialog.roles, contains('Ролей немає'));
    expect(dialog.table.emptyText, 'Жодного права: у користувача немає ролей');
  });

  testWidgets(
    'Ctrl+F takes the keyboard to the search from the table; the columns sort by a click on the header',
    (tester) async {
      final rpc = withAccess(FakeRpc())
        ..on(
          'access.effective.get',
          (_) => effectiveJson(
            olegId,
            'Олег Петренко',
            roles: [
              {'code': 'cashier', 'name': 'Касир'},
            ],
            permissions: [
              perm('b', 'Проведення: Списання з рахунку', 'через роль «Касир»'),
              perm('a', 'Друк: Списання з рахунку', 'тягне «Проведення: …»'),
              perm('c', 'Перегляд: Списання з рахунку', 'тягне «Друк: …»'),
            ],
          ),
        );
      final (_, dialog) = await _open(tester, rpc, olegId, 'Олег Петренко');
      await dialog.search.search('спис');
      await dialog.press(LogicalKeyboardKey.arrowDown);
      expect(dialog.table.hasFocus, isTrue);

      await dialog.first(DsFindScopeHarness.kind).find();
      expect(dialog.search.hasFocus, isTrue);
      // The query is selected: the next letters replace it.
      expect(dialog.search.text, 'спис');
      expect(dialog.search.allSelected, isTrue);
      await dialog.search.search('');

      final table = dialog.table;
      expect(table.columnTexts('Право'), [
        'Проведення: Списання з рахунку',
        'Друк: Списання з рахунку',
        'Перегляд: Списання з рахунку',
      ]);
      await table.sortBy('Право');
      expect(table.columnTexts('Право'), [
        'Друк: Списання з рахунку',
        'Перегляд: Списання з рахунку',
        'Проведення: Списання з рахунку',
      ]);
      await table.sortBy('Право');
      expect(table.columnTexts('Право'), [
        'Проведення: Списання з рахунку',
        'Перегляд: Списання з рахунку',
        'Друк: Списання з рахунку',
      ]);
      await table.sortBy('Чому');
      expect(table.columnTexts('Чому'), [
        'тягне «Друк: …»',
        'тягне «Проведення: …»',
        'через роль «Касир»',
      ]);
    },
  );

  testWidgets(
    'letters typed at once in the table are all in the search (web)',
    (tester) async {
      // The browser's text input is not the search's yet.
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      final rpc = withAccess(FakeRpc());
      final (_, dialog) = await _open(tester, rpc, olegId, 'Олег Петренко');
      await dialog.press(LogicalKeyboardKey.arrowDown);
      await dialog.keys.typeKeys('пров', settle: false);
      await dialog.settle();
      expect(dialog.search.hasFocus, isTrue);
      expect(dialog.search.text, 'пров');
    },
  );

  testWidgets('Ctrl+F and the letters at once: they replace the query (web)', (
    tester,
  ) async {
    refKeepsTypedKeys = true;
    addTearDown(() => refKeepsTypedKeys = kIsWeb);
    final hasFocus = browserTextFieldHasFocus;
    browserTextFieldHasFocus = () => false;
    addTearDown(() => browserTextFieldHasFocus = hasFocus);
    final rpc = withAccess(FakeRpc());
    final (_, dialog) = await _open(tester, rpc, olegId, 'Олег Петренко');
    await dialog.search.search('спис');
    await dialog.press(LogicalKeyboardKey.arrowDown);
    await dialog.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'пров');
    expect(dialog.search.hasFocus, isTrue);
    expect(dialog.search.text, 'пров');
  });

  testWidgets('on the desktop the next letter goes after the first one, not '
      'in place of it (the field selects all of itself on the focus)', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    try {
      final rpc = withAccess(FakeRpc());
      final (_, dialog) = await _open(tester, rpc, olegId, 'Олег Петренко');
      await dialog.press(LogicalKeyboardKey.arrowDown);
      await dialog.typeKeys('п');
      // The platform types the next letters into the field.
      await dialog.keys.typeAtCaret('ров');
      expect(dialog.search.text, 'пров');
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
