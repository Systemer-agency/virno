import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/notification.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import '../auth/auth_controller.dart';

/// A database role as `access.role.list` shows it: a system role from the seed
/// (read-only, updated by a release) or a role of the database. [seed] is the
/// code of the system role it is or was copied from; [users] is how many users
/// have it.
class RoleSummary {
  const RoleSummary({
    required this.id,
    required this.code,
    required this.name,
    this.description = '',
    this.system = false,
    this.seed,
    this.startSection,
    this.deleted = false,
    this.version = 0,
    this.users = 0,
  });

  factory RoleSummary.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RoleSummary(
      id: r.stringOr('id', ''),
      code: r.stringOr('code', ''),
      name: r.stringOr('name', r.stringOr('code', '')),
      description: r.stringOr('description', ''),
      system: r.boolOr('system', false),
      seed: r.optString('seed'),
      startSection: r.optString('startSection'),
      deleted: r.boolOr('deleted', false),
      version: r.intOr('version', 0),
      users: r.intOr('users', 0),
    );
  }

  final String id;
  final String code;
  final String name;
  final String description;
  final bool system;
  final String? seed;
  final String? startSection;
  final bool deleted;
  final int version;
  final int users;
}

/// A part of a role: a brick, an included role or an explicit permission. If
/// [known] is `false`, the build has no such part and it grants nothing.
class RolePart {
  const RolePart({
    required this.kind,
    required this.code,
    required this.label,
    this.known = true,
  });

  factory RolePart.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RolePart(
      kind: PartKind.parse(r.optString('kind')) ?? PartKind.permission,
      code: r.stringOr('code', ''),
      label: r.stringOr('label', r.stringOr('code', '')),
      known: r.boolOr('known', true),
    );
  }

  final PartKind kind;
  final String code;
  final String label;
  final bool known;
}

/// A code with its label: a permission (`sourceAdds`), a user, a role.
class CodeLabel {
  const CodeLabel(this.code, this.label);

  final String code;
  final String label;
}

/// A role card (`access.role.get`, `access.role.save`): the role, what it
/// consists of, how many permissions it grants, its users and, for a copy, what
/// the source system role grants that the copy does not («Додати ці права»).
class RoleView {
  const RoleView({
    required this.role,
    this.includes = const [],
    this.grants = const [],
    this.permissions = 0,
    this.assigned = const [],
    this.sourceAdds = const [],
  });

  factory RoleView.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RoleView(
      role: RoleSummary.fromJson(json),
      includes: [for (final p in r.mapList('includes')) RolePart.fromJson(p)],
      grants: [for (final p in r.mapList('grants')) RolePart.fromJson(p)],
      permissions: r.intOr('permissions', 0),
      assigned: [
        for (final u in r.mapList('assigned'))
          CodeLabel(
            JsonReader(u).stringOr('id', ''),
            JsonReader(u).stringOr('name', ''),
          ),
      ],
      sourceAdds: [
        for (final p in r.mapList('sourceAdds'))
          CodeLabel(
            JsonReader(p).stringOr('code', ''),
            JsonReader(p).stringOr('label', ''),
          ),
      ],
    );
  }

  final RoleSummary role;
  final List<RolePart> includes;
  final List<RolePart> grants;
  final int permissions;

  /// The users of the role: `id` and name.
  final List<CodeLabel> assigned;
  final List<CodeLabel> sourceAdds;
}

/// A step in the reason for a permission (`via` of `access.effective.get`).
class ReasonStep {
  const ReasonStep({
    required this.kind,
    required this.code,
    required this.label,
  });

  final String kind;
  final String code;
  final String label;
}

/// A permission from `access.effective.get`: whether the user has it and why
/// ([reason] is the server's text: «через роль «Казначей» → «Банк і каса:
/// робота»»).
class EffectivePermission {
  const EffectivePermission({
    required this.code,
    required this.label,
    required this.granted,
    this.reason = '',
    this.via = const [],
  });

  factory EffectivePermission.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return EffectivePermission(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', r.stringOr('code', '')),
      granted: r.boolOr('granted', false),
      reason: r.stringOr('reason', ''),
      via: [
        for (final s in r.mapList('via'))
          ReasonStep(
            kind: JsonReader(s).stringOr('kind', ''),
            code: JsonReader(s).stringOr('code', ''),
            label: JsonReader(s).stringOr('label', ''),
          ),
      ],
    );
  }

  final String code;
  final String label;
  final bool granted;
  final String reason;
  final List<ReasonStep> via;
}

/// A user's effective permissions (`access.effective.get`): their roles,
/// whether they have every permission ([all]), how many, and each with its
/// reason; when asked about one permission they lack, the roles that grant it
/// ([givenBy]).
class EffectiveAccess {
  const EffectiveAccess({
    required this.userId,
    required this.userName,
    this.roles = const [],
    this.all = false,
    this.count = 0,
    this.permissions = const [],
    this.givenBy = const [],
  });

  factory EffectiveAccess.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final user = JsonReader(r.mapOr('user'));
    List<CodeLabel> names(String key) => [
      for (final n in r.mapList(key))
        CodeLabel(
          JsonReader(n).stringOr('code', ''),
          JsonReader(n).stringOr('name', ''),
        ),
    ];
    return EffectiveAccess(
      userId: user.stringOr('id', ''),
      userName: user.stringOr('name', ''),
      roles: names('roles'),
      all: r.boolOr('all', false),
      count: r.intOr('count', 0),
      permissions: [
        for (final p in r.mapList('permissions'))
          EffectivePermission.fromJson(p),
      ],
      givenBy: names('givenBy'),
    );
  }

  final String userId;
  final String userName;

  /// His roles: code and name.
  final List<CodeLabel> roles;
  final bool all;
  final int count;
  final List<EffectivePermission> permissions;
  final List<CodeLabel> givenBy;
}

/// An action on a catalog object: the permission [code] and the action (`READ`,
/// `POST`…; `null` for a special permission). [implies] lists the permissions
/// it implies directly, as the server says («Проведення» → «Зміна» →
/// «Перегляд»).
class TreeAction {
  const TreeAction({
    required this.code,
    required this.label,
    this.action,
    this.implies = const [],
  });

  final String code;
  final String? action;
  final String label;
  final List<String> implies;
}

/// A catalog object: a document type, a catalog, a report, a processor, a form
/// or a special permission. [sections] are the menu sections it appears in, the
/// first being its home section (none for a special permission).
class TreeObject {
  const TreeObject({
    required this.object,
    required this.label,
    this.module = '',
    this.sections = const [],
    this.actions = const [],
  });

  final String object;
  final String label;
  final String module;
  final List<String> sections;
  final List<TreeAction> actions;

  /// The object's home section; `null` if none.
  String? get home => sections.firstOrNull;
}

/// A kind of catalog objects, with its objects.
class TreeKind {
  const TreeKind({
    required this.kind,
    required this.label,
    this.objects = const [],
  });

  final String kind;
  final String label;
  final List<TreeObject> objects;
}

/// A catalog brick («Банк і каса: робота») with [count] permissions;
/// [permissions] is filled only for the requested brick.
class TreeBrick {
  const TreeBrick({
    required this.code,
    required this.label,
    this.module = '',
    this.count = 0,
    this.permissions,
  });

  final String code;
  final String label;
  final String module;
  final int count;
  final List<CodeLabel>? permissions;
}

/// The build's permission catalog (`access.permissionTree.get`): [sections] are
/// the menu sections its objects appear in, in menu order.
class PermissionTree {
  const PermissionTree({
    this.count = 0,
    this.sections = const [],
    this.kinds = const [],
    this.bricks = const [],
  });

  factory PermissionTree.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PermissionTree(
      count: r.intOr('count', 0),
      sections: [
        for (final s in r.mapList('sections'))
          CodeLabel(
            JsonReader(s).stringOr('code', ''),
            JsonReader(s).stringOr('label', ''),
          ),
      ],
      kinds: [
        for (final k in r.mapList('kinds'))
          TreeKind(
            kind: JsonReader(k).stringOr('kind', ''),
            label: JsonReader(k).stringOr('label', ''),
            objects: [
              for (final o in JsonReader(k).mapList('objects'))
                TreeObject(
                  object: JsonReader(o).stringOr('object', ''),
                  label: JsonReader(o).stringOr('label', ''),
                  module: JsonReader(o).stringOr('module', ''),
                  sections: JsonReader(o).stringList('sections'),
                  actions: [
                    for (final a in JsonReader(o).mapList('actions'))
                      TreeAction(
                        code: JsonReader(a).stringOr('code', ''),
                        action: JsonReader(a).optString('action'),
                        label: JsonReader(a).stringOr('label', ''),
                        implies: JsonReader(a).stringList('implies'),
                      ),
                  ],
                ),
            ],
          ),
      ],
      bricks: [
        for (final b in r.mapList('bricks'))
          TreeBrick(
            code: JsonReader(b).stringOr('code', ''),
            label: JsonReader(b).stringOr('label', ''),
            module: JsonReader(b).stringOr('module', ''),
            count: JsonReader(b).intOr('count', 0),
            permissions: JsonReader(b).has('permissions')
                ? [
                    for (final p in JsonReader(b).mapList('permissions'))
                      CodeLabel(
                        JsonReader(p).stringOr('code', ''),
                        JsonReader(p).stringOr('label', ''),
                      ),
                  ]
                : null,
          ),
      ],
    );
  }

  final int count;
  final List<CodeLabel> sections;
  final List<TreeKind> kinds;
  final List<TreeBrick> bricks;

  /// The label of the permission [code] («Проведення: Списання з рахунку»),
  /// or the code when the catalog has none.
  String labelOf(String code) {
    for (final k in kinds) {
      for (final o in k.objects) {
        for (final a in o.actions) {
          if (a.code == code) {
            return a.action == null ? o.label : '${a.label}: ${o.label}';
          }
        }
      }
    }
    return code;
  }
}

/// `access.*`: the database roles, a user's roles and effective permissions
/// with reasons, and the permission catalog. Role writes belong to the
/// Enterprise editor (`users_slots.dart`). The server decides which methods the
/// caller may call (1007 with its text): the client checks no permission
/// itself.
class AccessApi {
  const AccessApi(this.rpc);

  final Rpc rpc;

  /// `access.role.list {includeDeleted}`.
  Future<List<RoleSummary>> roles({bool includeDeleted = false}) async => [
    for (final r in asJsonList(
      await rpc.call('access.role.list', {'includeDeleted': includeDeleted}),
      'access.role.list',
    ))
      if (r is Map) RoleSummary.fromJson(asJsonMap(r)),
  ];

  /// `access.role.get {id}`.
  Future<RoleView> role(String id) async => RoleView.fromJson(
    asJsonMap(await rpc.call('access.role.get', {'id': id}), 'access.role.get'),
  );

  /// `access.role.get {code}`: a role a role includes is named by code.
  Future<RoleView> roleByCode(String code) async => RoleView.fromJson(
    asJsonMap(
      await rpc.call('access.role.get', {'code': code}),
      'access.role.get',
    ),
  );

  /// `access.userRoles.set {user, roles}`: exactly these roles in this
  /// order.
  Future<EffectiveAccess> setUserRoles(String user, List<String> roles) async =>
      EffectiveAccess.fromJson(
        asJsonMap(
          await rpc.call('access.userRoles.set', {
            'user': user,
            'roles': roles,
          }),
          'access.userRoles.set',
        ),
      );

  /// `access.effective.get {user?, brief?}`: without [user], the caller's own;
  /// with [brief], only the roles and the number of permissions, without the
  /// list.
  Future<EffectiveAccess> effective({String? user, bool brief = false}) async =>
      EffectiveAccess.fromJson(
        asJsonMap(
          await rpc.call('access.effective.get', {
            'user': ?user,
            if (brief) 'brief': true,
          }),
          'access.effective.get',
        ),
      );

  /// `access.permissionTree.get {brick?}`: with [brick], its permissions too.
  Future<PermissionTree> tree({String? brick}) async => PermissionTree.fromJson(
    asJsonMap(
      await rpc.call('access.permissionTree.get', {'brick': ?brick}),
      'access.permissionTree.get',
    ),
  );
}

final accessApiProvider = Provider<AccessApi>(
  (ref) => AccessApi(ref.watch(rpcProvider)),
);

/// Whether a change in the feed concerns the database's roles or users: every
/// write of `access.*` and `user.*` gives an `access` row; `"*"` means the
/// database was replaced.
bool isAccessChange(ChangeNotification c) =>
    c.kind == AuditEntity.access ||
    c.kind == AuditEntity.user ||
    c.entity == '*';

/// Reloads the calling provider on every change of the roles or the users
/// ([isAccessChange]).
void reloadAccess(Ref ref) => reloadOnChanges(ref, isAccessChange);

/// The signed-in user's roles and how many permissions they grant
/// (`access.effective.get {brief}`), re-read on every change of the roles.
/// `null` if nobody is signed in or it could not be read (then nothing is
/// shown: the server still rejects what the user may not do).
final ownAccessProvider = FutureProvider<EffectiveAccess?>((ref) async {
  reloadAccess(ref);
  ref.watch(sessionBaseProvider);
  if (ref.watch(currentUserProvider) == null) return null;
  try {
    return await ref.watch(accessApiProvider).effective(brief: true);
  } on Object {
    return null;
  }
});

/// Whether the signed-in user has no role in this database («Користувач без
/// жодної ролі»): the menu has only what everybody has, and the program says so
/// once instead of a rejection on every screen.
final hasNoRolesProvider = Provider<bool>((ref) {
  final own = ref.watch(ownAccessProvider).value;
  return own != null && !own.all && own.roles.isEmpty;
});

/// `access.role.list` (including roles marked for deletion if requested),
/// re-read whenever the roles change.
final rolesListProvider = FutureProvider.autoDispose
    .family<List<RoleSummary>, bool>((ref, includeDeleted) {
      reloadAccess(ref);
      return ref.watch(accessApiProvider).roles(includeDeleted: includeDeleted);
    });

/// The catalog of permissions of the build: it changes only with the
/// build, so it is read once per session.
final permissionTreeProvider = FutureProvider<PermissionTree>(
  (ref) => ref.watch(accessApiProvider).tree(),
);

/// The permissions of the brick [code] («Банк і каса: робота»): they
/// change only with the build.
final brickPermissionsProvider = FutureProvider.family<List<String>, String>((
  ref,
  code,
) async {
  final tree = await ref.watch(accessApiProvider).tree(brick: code);
  final brick = tree.bricks.where((b) => b.code == code).firstOrNull;
  return [for (final p in brick?.permissions ?? const <CodeLabel>[]) p.code];
});

/// Each user's role names (`userId` → names in role order), from
/// `access.role.get` for every role that has users. Empty when the caller may
/// not read roles (1007), so the column stays empty.
final userRoleNamesProvider =
    FutureProvider.autoDispose<Map<String, List<String>>>((ref) async {
      reloadAccess(ref);
      final api = ref.watch(accessApiProvider);
      final List<RoleSummary> roles;
      try {
        roles = await api.roles();
      } on Object {
        return const {};
      }
      final result = <String, List<String>>{};
      final views = await Future.wait([
        for (final r in roles)
          if (r.users > 0 && !r.deleted) api.role(r.id),
      ]);
      for (final v in views) {
        for (final u in v.assigned) {
          (result[u.code] ??= []).add(v.role.name);
        }
      }
      return result;
    });
