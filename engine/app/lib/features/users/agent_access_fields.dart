/// The «Доступ» field, which sets what an agent token allows; «Видати токен
/// агента» and «Підключити ШІ-агента» share it. There are no personal data
/// areas: the agent acts on behalf of the user who issues the token and sees
/// what they see.
library;

import '../../core/models/meta.dart';
import '../../core/models/server_enums.g.dart';

/// «Доступ»: «Лише читання» (the default of both dialogs) or «Читання і
/// запис».
final agentAccessField = FieldMeta(
  name: 'access',
  label: 'Доступ',
  kind: FieldKind.enum_,
  required: true,
  enumValues: [
    EnumValue(
      value: TokenAccess.read.wire,
      label: 'Лише читання',
      hint: 'Лише методи, що нічого не змінюють',
    ),
    EnumValue(
      value: TokenAccess.write.wire,
      label: 'Читання і запис',
      hint:
          'Довідники, документи, проведення й звітність; '
          'адміністрування — ніколи',
    ),
  ],
);

/// The text that every token-issuing dialog shows about the agent: it acts on
/// behalf of the current user and sees everything the user sees.
const agentOnYourBehalfText =
    'Агент діятиме від вашого імені й бачитиме все, що бачите ви, — '
    'включно із зарплатами й персональними даними працівників. У журналі '
    'змін його дії записано на вас з позначкою «через ШІ-агента».';
