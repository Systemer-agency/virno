import '../../core/models/meta.dart';
import 'server_admin.dart';

/// «Пароль» of the login form.
const loginPasswordField = FieldMeta(
  name: 'password',
  label: 'Пароль',
  kind: FieldKind.string,
  masked: true,
);

/// «Новий пароль» for a user without a password («Задайте пароль, щоб увійти»).
/// It is named as in `auth.password.set`, so that method's 1001 lands under the
/// field.
const newPasswordField = FieldMeta(
  name: 'password',
  label: 'Новий пароль',
  kind: FieldKind.string,
  masked: true,
  hint: 'Від 6 до 128 символів',
);

const repeatPasswordField = FieldMeta(
  name: 'repeat',
  label: 'Повтор пароля',
  kind: FieldKind.string,
  masked: true,
);

/// The fields under «Хто ви?»: the password for a user who has one; a new
/// password and its repeat for a user who has none (or who is changing the one
/// the administrator gave).
List<FieldMeta> loginPasswordFields(bool hasPassword) => hasPassword
    ? const [loginPasswordField]
    : const [newPasswordField, repeatPasswordField];

/// The banner for changing the password the administrator gave.
const changePasswordText =
    'Адміністратор бази просить задати свій пароль: введіть новий пароль '
    'двічі. Надалі вхід — лише з ним.';

/// The new password is the one the administrator gave.
const sameAsGivenText =
    'Новий пароль має відрізнятися від пароля, який дав адміністратор';

/// Where a user's password comes from on a network server (the stand): the
/// database administrator gives it and sets a new one if it is lost; there is
/// no other way there.
const passwordFromAdminHint =
    'Пароль дає адміністратор бази. Не отримали чи забули — попросіть '
    'його задати новий: «Адміністрування → Користувачі → Задати пароль…».';

/// The same for the program on one's own computer, shown after a rejected
/// password.
const passwordForgottenHint =
    'Забули пароль? Дані на місці. Як задати новий — '
    '$forgottenPasswordPlace.';
