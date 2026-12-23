import '../../core/rpc/rpc_exception.dart';

/// The minimum length, in characters, of every password in the program
/// (`engine::users`): a user's and the program administrator's.
const minPasswordLength = 6;
const maxPasswordLength = 128;

/// Checks a new password before asking the server (which repeats the checks):
/// the length, and the [repeat] when the form asks for one. [missing] is the
/// message for an empty field.
List<FieldMessage> newPasswordMessages(
  String password, {
  required String missing,
  String field = 'password',
  String? repeat,
  String repeatField = 'repeat',
}) => [
  if (password.isEmpty)
    FieldMessage(field: field, message: missing)
  else if (password.length < minPasswordLength)
    FieldMessage(
      field: field,
      message: 'Пароль має бути щонайменше $minPasswordLength символів',
    )
  else if (password.length > maxPasswordLength)
    FieldMessage(
      field: field,
      message: 'Пароль — не довше $maxPasswordLength символів',
    ),
  if (repeat != null && password != repeat)
    FieldMessage(field: repeatField, message: 'Паролі не збігаються'),
];
