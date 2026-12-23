import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/validation/form_validation.dart';
import '../auth_api.dart';

/// «Пароль адміністратора програми».
const serverPasswordField = FieldMeta(
  name: 'serverPassword',
  label: 'Пароль адміністратора програми',
  kind: FieldKind.string,
  masked: true,
);

/// Asks the server whether [password] is the program administrator's: returns
/// `null` if it is, else the rejection message (a wrong password, too many
/// attempts). It calls `server.journal.list {limit: 1}`, the one method that
/// needs only the password.
Future<String?> serverPasswordRefusal(AuthApi api, String password) async {
  try {
    await api.serverJournal(serverPassword: password, limit: 1);
    return null;
  } on RpcException catch (e) {
    final data = e.data;
    final reason = data is Map ? data['reason'] : null;
    if (!e.isAuth || reason != 'SERVER_PASSWORD') rethrow;
    return e.message;
  }
}

/// «Пароль адміністратора програми», asked for when a server action needs it.
/// The server checks the password before the dialog closes
/// ([serverPasswordRefusal]), so the error for a wrong one stays under the
/// field. Pops the password; Enter confirms (there is one field), Esc cancels.
class ServerPasswordDialog extends ConsumerWidget {
  const ServerPasswordDialog({super.key, required this.action});

  /// The action that asks for the password: «Нова база», «Журнал серверних
  /// дій».
  final String action;

  @override
  Widget build(BuildContext context, WidgetRef ref) => FormDialog<String>(
    id: 'server-password',
    title: action,
    message:
        'Пароль задали під час першого запуску програми. Його питають '
        'один раз, доки ви працюєте з базами.',
    fields: const [serverPasswordField],
    saveLabel: 'Продовжити',
    size: DialogSize.small,
    save: (values) async {
      final password = values[serverPasswordField.name]?.toString() ?? '';
      if (password.isEmpty) {
        throw clientValidationError(const [
          FieldMessage(
            field: 'serverPassword',
            message: 'Введіть пароль адміністратора програми',
          ),
        ]);
      }
      final refusal = await serverPasswordRefusal(
        ref.read(authApiProvider),
        password,
      );
      if (refusal != null) {
        throw clientValidationError([
          FieldMessage(field: serverPasswordField.name, message: refusal),
        ]);
      }
      return password;
    },
  );
}
