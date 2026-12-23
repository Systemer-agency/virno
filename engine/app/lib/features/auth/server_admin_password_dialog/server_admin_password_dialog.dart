import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/validation/form_validation.dart';
import '../auth_api.dart';
import '../auth_controller.dart';
import '../new_password.dart';
import '../server_admin.dart';
import '../server_password_dialog/server_password_dialog.dart';

/// What [ServerAdminPasswordDialog] pops after saving (`null` if cancelled).
enum ServerAdminPasswordOutcome { saved }

const _current = FieldMeta(
  name: 'serverPassword',
  label: 'Чинний пароль адміністратора програми',
  kind: FieldKind.string,
  masked: true,
);
const _password = FieldMeta(
  name: 'password',
  label: 'Новий пароль адміністратора програми',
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

/// «Змінити пароль адміністратора програми» (`server.adminPassword.set`): with
/// the current one; without one set yet — the first one, on this computer only
/// (the server says it: `canSetFirst`). A password of the environment of the
/// server is not changed here. Pops [ServerAdminPasswordOutcome.saved].
class ServerAdminPasswordDialog extends ConsumerWidget {
  const ServerAdminPasswordDialog({super.key, required this.first});

  /// No password yet: the first one, without the current.
  final bool first;

  @override
  Widget build(
    BuildContext context,
    WidgetRef ref,
  ) => FormDialog<ServerAdminPasswordOutcome>(
    id: 'server-admin-password',
    title: first
        ? 'Задати пароль адміністратора програми'
        : 'Змінити пароль адміністратора програми',
    message:
        'Цей пароль захищає всі ваші бази: програма питає його, коли базу '
        'створюють, скидають чи видаляють і коли змінюють мережевий доступ. '
        'Паролі, з якими люди входять у бази, не зміняться.',
    fields: [if (!first) _current, _password, _repeat],
    saveLabel: 'Зберегти',
    save: (values) async {
      String text(String name) => values[name]?.toString() ?? '';
      final password = text('password');
      final current = text('serverPassword');
      final errors = [
        if (!first && current.isEmpty)
          const FieldMessage(
            field: 'serverPassword',
            message: 'Введіть чинний пароль адміністратора програми',
          ),
        ...newPasswordMessages(
          password,
          missing: 'Введіть новий пароль',
          repeat: text('repeat'),
        ),
      ];
      if (errors.isNotEmpty) throw clientValidationError(errors);
      // The password set on the server is the session's, even if the dialog
      // has gone meanwhile: the controllers are read before the gap.
      final admin = ref.read(serverAdminProvider.notifier);
      final auth = ref.read(authProvider.notifier);
      try {
        await ref
            .read(authApiProvider)
            .setServerPassword(
              password: password,
              serverPassword: first ? null : current,
            );
      } on RpcException catch (e) {
        if (!isServerPasswordRefusal(e)) rethrow;
        throw clientValidationError([
          FieldMessage(field: serverPasswordField.name, message: e.message),
        ]);
      }
      // From now on the program keeps the new password.
      admin.enter(password);
      await auth.refreshStatus();
      return ServerAdminPasswordOutcome.saved;
    },
  );
}
