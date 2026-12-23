import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/validation/form_validation.dart';
import '../auth_api.dart';
import '../auth_controller.dart';

/// The value [PasswordDialog] pops after a change (`null` if cancelled).
enum PasswordOutcome { changed }

const _current = FieldMeta(
  name: 'currentPassword',
  label: 'Поточний пароль',
  kind: FieldKind.string,
  masked: true,
);
const _password = FieldMeta(
  name: 'password',
  label: 'Новий пароль',
  kind: FieldKind.string,
  masked: true,
  hint: 'Від 6 до 128 символів',
);
const _repeat = FieldMeta(
  name: 'repeat',
  label: 'Повтор пароля',
  kind: FieldKind.string,
  masked: true,
);

/// Another user's password: the user replaces it with their own at first login
/// (`mustChangePassword`), on by default.
const mustChangePasswordField = FieldMeta(
  name: 'mustChangePassword',
  label: 'Попросити змінити пароль під час першого входу',
  kind: FieldKind.bool_,
  hint: 'Людина ввійде з цим паролем і одразу задасть свій',
);

/// «Змінити пароль…» of the signed-in user and «Задати пароль…» for another
/// user; changing your own password requires the current one. A password is
/// never removed (every login has a password). Pops [PasswordOutcome.changed].
///
/// A dialog of password fields built on [FormDialog]. The client checks the
/// length and the repeated password before `user.setPassword` (the server
/// checks them again).
class PasswordDialog extends ConsumerWidget {
  const PasswordDialog({
    super.key,
    required this.userId,
    required this.userName,
    required this.hasPassword,
    required this.self,
  });

  final String userId;
  final String userName;

  /// Whether the user currently has a password.
  final bool hasPassword;

  /// Whether this is the signed-in user's own password.
  final bool self;

  bool get _asksCurrent => self && hasPassword;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    Future<PasswordOutcome> save(Map<String, Object?> values) async {
      String text(String name) => values[name]?.toString() ?? '';
      final password = text('password');
      final current = text('currentPassword');
      final errors = [
        if (password.isEmpty)
          const FieldMessage(field: 'password', message: 'Введіть новий пароль')
        else if (password.length < 6)
          const FieldMessage(
            field: 'password',
            message: 'Пароль має бути щонайменше 6 символів',
          )
        else if (password.length > 128)
          const FieldMessage(
            field: 'password',
            message: 'Пароль — не довше 128 символів',
          ),
        if (password != text('repeat'))
          const FieldMessage(field: 'repeat', message: 'Паролі не збігаються'),
        if (_asksCurrent && current.isEmpty)
          const FieldMessage(
            field: 'currentPassword',
            message: 'Введіть поточний пароль',
          ),
      ];
      if (errors.isNotEmpty) throw clientValidationError(errors);
      // The session learns of its new password even if the dialog has gone.
      final auth = ref.read(authProvider.notifier);
      await ref
          .read(authApiProvider)
          .userSetPassword(
            id: userId,
            password: password,
            currentPassword: _asksCurrent ? current : null,
            mustChangePassword: self
                ? null
                : values[mustChangePasswordField.name] == true,
          );
      if (self) auth.passwordChanged(hasPassword: true);
      return PasswordOutcome.changed;
    }

    return FormDialog<PasswordOutcome>(
      id: 'password',
      title: self
          ? (hasPassword ? 'Змінити пароль' : 'Задати пароль')
          : 'Пароль користувача «$userName»',
      message: self
          ? null
          : 'Ви змінюєте пароль користувача «$userName». '
                'Подію буде записано в журнал змін.',
      fields: [
        if (_asksCurrent) _current,
        _password,
        _repeat,
        if (!self) mustChangePasswordField,
      ],
      initial: {if (!self) mustChangePasswordField.name: true},
      saveLabel: 'Зберегти',
      save: save,
    );
  }
}
