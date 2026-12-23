import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/models/meta.dart';
import '../../../../core/rpc/rpc_exception.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../../../core/ui/form_dialog/form_dialog.dart';
import '../../../auth/auth_api.dart';
import '../../../auth/password_dialog/password_dialog.dart'
    show mustChangePasswordField;
import '../../access_api.dart';
import '../../check_list/check_list.dart';

const _name = FieldMeta(
  name: 'name',
  label: 'Ім\'я',
  kind: FieldKind.string,
  required: true,
  hint: 'Як у журналі змін: «Коваль Анна»',
);
const _position = FieldMeta(
  name: 'position',
  label: 'Посада',
  kind: FieldKind.string,
  hint: 'Друкується в рядку «Склав» звітів',
);

/// The password of a new user. A user is never created without one: on a
/// network server, whoever picked the name first would set it.
const _password = FieldMeta(
  name: 'password',
  label: 'Пароль',
  kind: FieldKind.string,
  masked: true,
  required: true,
  hint: 'Від 6 до 128 символів; скажіть його людині',
);
const _repeat = FieldMeta(
  name: 'repeat',
  label: 'Повтор пароля',
  kind: FieldKind.string,
  masked: true,
  required: true,
);

/// The fields for a new user and for an edited one.
const _newFields = [
  _name,
  _position,
  _password,
  _repeat,
  mustChangePasswordField,
];
const _changedFields = [_name, _position];

/// «Створити» / «Змінити» a user: «Ім'я», «Посада» and «Ролі», which are the
/// database's roles (`access.role.list`), several at once. A new user gets a
/// password here (required, with «Попросити змінити пароль під час першого
/// входу» on by default); an existing user's password is changed by a separate
/// action. An AI agent is not a user: it acts on behalf of the user who issued
/// its token. Pops the saved user.
///
/// A new user needs at least one role (the dialog asks for the roles; without
/// them the user could do nothing in the database). The client preselects
/// nothing, and without the list of roles the user is not created. An existing
/// user's changed roles are saved with `access.userRoles.set`; the server keeps
/// somebody with «Користувачі й ролі» (1006 with its text).
///
/// Enter moves to the next field and box, Ctrl+Enter saves; Esc asks first if
/// there are changes.
class UserDialog extends ConsumerStatefulWidget {
  const UserDialog({super.key, this.user});

  /// `null` for a new user.
  final UserInfo? user;

  @override
  ConsumerState<UserDialog> createState() => _UserDialogState();
}

class _UserDialogState extends ConsumerState<UserDialog> {
  /// The saved user after `user.update`, when the roles failed after it.
  UserInfo? _updated;

  /// The user's roles as saved (`null` if not read yet) and as the dialog shows
  /// them.
  List<String>? _savedRoles;
  List<String> _roles = const [];
  bool _rolesTouched = false;
  Object? _rolesLoadFailure;

  bool get _isNew => widget.user == null;

  @override
  void initState() {
    super.initState();
    if (widget.user case final u?) unawaited(_loadRoles(u.id));
  }

  Future<void> _loadRoles(String user) async {
    try {
      final access = await ref.read(accessApiProvider).effective(user: user);
      if (!mounted) return;
      setState(() {
        _savedRoles = [for (final r in access.roles) r.code];
        if (!_rolesTouched) _roles = _savedRoles!;
      });
    } on Object catch (e) {
      if (mounted) setState(() => _rolesLoadFailure = e);
    }
  }

  void _onRoles(List<String> roles) => setState(() {
    _roles = roles;
    _rolesTouched = true;
  });

  bool get _rolesChanged =>
      _rolesTouched && !listEquals(_roles, _savedRoles ?? const []);

  Future<UserInfo> _save(Map<String, Object?> values) async {
    final name = (values['name']?.toString() ?? '').trim();
    final position = (values['position']?.toString() ?? '').trim();
    final api = ref.read(authApiProvider);
    final access = ref.read(accessApiProvider);
    final u = _updated ?? widget.user;
    if (u == null) {
      return api.userCreate(
        name: name,
        position: position,
        password: values['password']?.toString() ?? '',
        mustChangePassword: values[mustChangePasswordField.name] == true,
        roles: _roles,
      );
    }
    // The name and the position go to the server only when they differ from the
    // saved user (after a refused change of the roles the user is already
    // saved).
    final saved = name != u.name || position != u.position
        ? await api.userUpdate(
            id: u.id,
            version: u.version,
            name: name,
            position: position,
          )
        : u;
    _updated = saved;
    if (_rolesChanged) await access.setUserRoles(saved.id, _roles);
    return saved;
  }

  /// The password of a new user and its repeat, and his roles (the
  /// empty name, password and repeat the dialog refuses as required).
  List<FieldMessage> _check(Map<String, Object?> values) {
    if (!_isNew) return const [];
    final password = values['password']?.toString() ?? '';
    return [
      if (password.isNotEmpty && password.length < 6)
        const FieldMessage(
          field: 'password',
          message: 'Пароль має бути щонайменше 6 символів',
        )
      else if (password.length > 128)
        const FieldMessage(
          field: 'password',
          message: 'Пароль — не довше 128 символів',
        ),
      if (password.isNotEmpty && password != values['repeat']?.toString())
        const FieldMessage(field: 'repeat', message: 'Паролі не збігаються'),
      if (_roles.isEmpty)
        FieldMessage(
          field: 'roles',
          message: ref.read(rolesListProvider(false)).hasValue
              ? 'Виберіть ролі: без ролі користувач нічого не зможе в цій базі'
              : 'Користувача не створено: переліку ролей бази немає, тож '
                    'вибрати роль не можна',
        ),
    ];
  }

  String get _title => switch (widget.user) {
    null => 'Новий користувач',
    final u => 'Користувач «${u.name}»',
  };

  @override
  Widget build(BuildContext context) {
    final u = widget.user;
    final rolesValue = ref.watch(rolesListProvider(false));
    return FormDialog<UserInfo>(
      id: 'user',
      title: _title,
      fields: _isNew ? _newFields : _changedFields,
      initial: {
        if (u != null) ...{
          'name': u.name,
          'position': u.position,
        } else
          mustChangePasswordField.name: true,
      },
      autofocus: 'name',
      save: _save,
      check: _check,
      header: u == null
          ? Text(
              key: const Key('user-dialog-message'),
              'Скажіть людині її пароль. З позначкою «Попросити змінити '
              'пароль під час першого входу» вона ввійде з ним і одразу '
              'задасть свій.\n'
              'ШІ-агента окремим користувачем не створюють: кожен видає '
              'собі токен на вкладці «Токени агентів», і агент діє від '
              'його імені.',
              style: DsText.caption(context),
            )
          : null,
      outside: const {'roles'},
      changed: () => _rolesChanged,
      below: (context, scope) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const SizedBox(height: DsSpace.lg),
          Text('Ролі', style: DsText.strong(context)),
          Text(
            'Що людина може в цій базі: ролі додають права одна одній. '
            'Склад ролей — на вкладці «Ролі».',
            style: DsText.captionMuted(context),
          ),
          const SizedBox(height: DsSpace.xs),
          ..._rolesField(rolesValue, scope),
        ],
      ),
    );
  }

  List<Widget> _rolesField(
    AsyncValue<List<RoleSummary>> value,
    FormDialogScope scope,
  ) {
    final message = scope.fieldMessages['roles'];
    final error = value.error ?? _rolesLoadFailure;
    final roles = error == null && (_isNew || _savedRoles != null)
        ? value.value
        : null;
    if (roles == null) {
      return [
        if (error != null)
          ErrorPanel(
            key: const Key('user-roles-error'),
            error: error,
            compact: true,
          )
        else
          const BusyBar(busy: true),
        if (message != null)
          CheckList(
            name: 'roles',
            items: const [],
            selected: const {},
            errorText: message,
          ),
      ];
    }
    return [
      CheckList(
        name: 'roles',
        items: [
          for (final r in roles)
            CheckListItem(r.code, r.name, hint: r.description),
        ],
        selected: _roles.toSet(),
        itemWidth: 250,
        errorText: message,
        onChanged: scope.busy
            ? null
            : (roles) {
                scope.edited('roles');
                _onRoles(roles);
              },
      ),
    ];
  }
}
