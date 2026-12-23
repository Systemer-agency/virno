// `access.*` responses for the tests of the role screens: a small catalog of
// permissions, the system roles «Адміністратор» and «Казначей», a copy of
// «Казначей» and a custom role.
import 'package:oblik/core/json.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures_auth.dart';

const adminRoleId = '0192f000-0000-7000-8000-00000000r001';
const treasurerRoleId = '0192f000-0000-7000-8000-00000000r002';
const cashierRoleId = '0192f000-0000-7000-8000-00000000r003';

const bankRead = 'document:cash.bank_payment:READ';
const bankCreate = 'document:cash.bank_payment:CREATE';
const bankPost = 'document:cash.bank_payment:POST';
const salaryRead = 'document:payroll.salary_payment:READ';
const salaryPost = 'document:payroll.salary_payment:POST';
const balanceRun = 'report:trial_balance:RUN';
const usersSpecial = 'special:admin_users';

JsonMap _action(
  String kind,
  String object,
  String? action,
  String label, {
  List<String> implies = const [],
}) => {
  'code': action == null ? '$kind:$object' : '$kind:$object:$action',
  'action': action,
  'label': label,
  if (implies.isNotEmpty) 'implies': implies,
};

/// `access.permissionTree.get`: two documents (in «Банк і каса» and «Зарплата»;
/// «Створення» and «Проведення» imply «Перегляд»), a report (in «Звітність»), a
/// special permission (in no section); the bricks «Банк і каса: робота» and
/// «Користувачі й ролі».
JsonMap treeJson({String? brick}) => {
  'count': 8,
  'sections': [
    {'code': 'cash', 'label': 'Банк і каса'},
    {'code': 'payroll', 'label': 'Зарплата'},
    {'code': 'reporting', 'label': 'Звітність'},
  ],
  'kinds': [
    {
      'kind': 'document',
      'label': 'Документи',
      'objects': [
        {
          'object': 'cash.bank_payment',
          'label': 'Списання з рахунку',
          'module': 'cash',
          'sections': ['cash'],
          'actions': [
            _action('document', 'cash.bank_payment', 'READ', 'Перегляд'),
            _action(
              'document',
              'cash.bank_payment',
              'CREATE',
              'Створення',
              implies: [bankRead],
            ),
            _action(
              'document',
              'cash.bank_payment',
              'POST',
              'Проведення',
              implies: [bankRead],
            ),
          ],
        },
        {
          'object': 'payroll.salary_payment',
          'label': 'Виплата зарплати',
          'module': 'payroll',
          'sections': ['payroll', 'cash'],
          'actions': [
            _action('document', 'payroll.salary_payment', 'READ', 'Перегляд'),
            _action(
              'document',
              'payroll.salary_payment',
              'POST',
              'Проведення',
              implies: [salaryRead],
            ),
          ],
        },
      ],
    },
    {
      'kind': 'report',
      'label': 'Звіти',
      'objects': [
        {
          'object': 'trial_balance',
          'label': 'Оборотно-сальдова відомість',
          'module': 'engine',
          'sections': ['reporting'],
          'actions': [_action('report', 'trial_balance', 'RUN', 'Запуск')],
        },
      ],
    },
    {
      'kind': 'special',
      'label': 'Спеціальні права',
      'objects': [
        {
          'object': 'admin_users',
          'label': 'Користувачі й ролі',
          'module': 'engine',
          'actions': [
            _action('special', 'admin_users', null, 'Користувачі й ролі'),
          ],
        },
      ],
    },
  ],
  'bricks': [
    {
      'code': 'cash_work',
      'label': 'Банк і каса: робота',
      'module': 'engine',
      'count': 3,
      if (brick == 'cash_work')
        'permissions': [
          {'code': bankRead, 'label': 'Перегляд: Списання з рахунку'},
          {'code': bankCreate, 'label': 'Створення: Списання з рахунку'},
          {'code': bankPost, 'label': 'Проведення: Списання з рахунку'},
        ],
    },
    {
      'code': 'admin_users',
      'label': 'Користувачі й ролі',
      'module': 'engine',
      'count': 1,
      if (brick == 'admin_users')
        'permissions': [
          {'code': usersSpecial, 'label': 'Користувачі й ролі'},
        ],
    },
  ],
};

JsonMap roleSummaryJson(
  String id,
  String code,
  String name, {
  bool system = false,
  String? seed,
  bool deleted = false,
  int users = 0,
  int version = 1,
  String description = '',
}) => {
  'id': id,
  'code': code,
  'name': name,
  'description': description,
  'system': system,
  'seed': seed ?? (system ? code : null),
  'startSection': null,
  'deleted': deleted,
  'version': version,
  'users': users,
};

final adminRole = roleSummaryJson(
  adminRoleId,
  'administrator',
  'Адміністратор',
  system: true,
  users: 1,
  description: 'Усі права',
);
final treasurerRole = roleSummaryJson(
  treasurerRoleId,
  'treasurer',
  'Казначей',
  system: true,
  description: 'Банк і каса',
);
final cashierRole = roleSummaryJson(
  cashierRoleId,
  'cashier',
  'Касир',
  seed: 'treasurer',
  users: 1,
);

JsonMap part(String kind, String code, String label) => {
  'kind': kind,
  'code': code,
  'label': label,
  'known': true,
};

/// `access.role.get` of a role.
JsonMap roleViewJson(
  JsonMap summary, {
  List<JsonMap> includes = const [],
  List<JsonMap> grants = const [],
  int permissions = 0,
  List<JsonMap> assigned = const [],
  List<JsonMap> sourceAdds = const [],
}) => {
  ...summary,
  'includes': includes,
  'grants': grants,
  'permissions': permissions,
  'assigned': assigned,
  'sourceAdds': sourceAdds,
};

final adminView = roleViewJson(
  adminRole,
  grants: [part('PERMISSION', '*', 'Усі права')],
  permissions: 8,
  assigned: [
    {'id': annaId, 'name': 'Анна Коваль'},
  ],
);
final treasurerView = roleViewJson(
  treasurerRole,
  includes: [part('BRICK', 'cash_work', 'Банк і каса: робота')],
  grants: [part('PERMISSION', salaryRead, 'Перегляд: Виплата зарплати')],
  permissions: 4,
);
final cashierView = roleViewJson(
  cashierRole,
  includes: [part('BRICK', 'cash_work', 'Банк і каса: робота')],
  permissions: 3,
  assigned: [
    {'id': olegId, 'name': 'Олег Петренко'},
  ],
  sourceAdds: [
    {'code': salaryRead, 'label': 'Перегляд: Виплата зарплати'},
  ],
);

/// `access.effective.get` of a user with [roles].
JsonMap effectiveJson(
  String userId,
  String name, {
  List<JsonMap> roles = const [],
  bool all = false,
  List<JsonMap> permissions = const [],
}) => {
  'user': {'id': userId, 'name': name},
  'roles': roles,
  'all': all,
  'count': permissions.length,
  'permissions': permissions,
  'givenBy': <JsonMap>[],
};

JsonMap perm(String code, String label, String reason) => {
  'code': code,
  'label': label,
  'granted': true,
  'reason': reason,
  'via': <JsonMap>[],
};

/// [rpc] with the answers of `access.*`: the roles, their cards (by id and
/// by code), the catalog, the effective permissions of Анна (everything)
/// and Олег («Касир»).
FakeRpc withAccess(FakeRpc rpc) {
  final views = {
    adminRoleId: adminView,
    treasurerRoleId: treasurerView,
    cashierRoleId: cashierView,
  };
  return rpc
    ..on('access.role.list', (p) => [adminRole, cashierRole, treasurerRole])
    ..on('access.role.get', (p) {
      final id = p['id'];
      if (id != null) return views[id];
      return views.values.firstWhere((v) => v['code'] == p['code']);
    })
    ..on(
      'access.permissionTree.get',
      (p) => treeJson(brick: p['brick']?.toString()),
    )
    ..on(
      'access.effective.get',
      (p) => p['user'] == olegId
          ? effectiveJson(
              olegId,
              'Олег Петренко',
              roles: [
                {'code': 'cashier', 'name': 'Касир'},
              ],
              permissions: [
                perm(
                  bankRead,
                  'Перегляд: Списання з рахунку',
                  'через роль «Касир» → «Банк і каса: робота»',
                ),
                perm(
                  bankPost,
                  'Проведення: Списання з рахунку',
                  'через роль «Касир» → «Банк і каса: робота»',
                ),
              ],
            )
          : effectiveJson(
              annaId,
              'Анна Коваль',
              roles: [
                {'code': 'administrator', 'name': 'Адміністратор'},
              ],
              all: true,
              permissions: [
                perm(
                  bankRead,
                  'Перегляд: Списання з рахунку',
                  'через роль «Адміністратор» → Усі права',
                ),
              ],
            ),
    );
}
