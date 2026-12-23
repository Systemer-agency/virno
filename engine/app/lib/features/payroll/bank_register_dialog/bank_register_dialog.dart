import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../payroll_api.dart';

/// Opens «Реєстр зарплатного проєкту для банку» of the salary payment
/// [doc] and returns the message of the saved file, or `null` when the
/// dialog was cancelled.
Future<String?> showBankRegisterDialog(
  BuildContext context, {
  required String doc,
  required String org,
}) => showAppDialog<String>(
  context,
  builder: (_) => BankRegisterDialog(doc: doc, org: org),
);

const _encoding = FieldMeta(
  name: 'encoding',
  label: 'Кодування файла',
  kind: FieldKind.enum_,
  required: true,
  enumValues: [
    EnumValue(
      value: 'windows-1251',
      label: 'windows-1251',
      hint: 'Типове для клієнт-банків України',
    ),
    EnumValue(value: 'UTF-8', label: 'UTF-8'),
  ],
);

/// The message of a saved register: how many employees and the sum, then
/// where the file is.
String bankRegisterMessage(BankRegisterFile file, String saved) =>
    'Реєстр зарплатного проєкту: працівників ${file.count}, '
    'разом ${Fmt.amount(file.total)} грн. $saved';

/// «Реєстр зарплатного проєкту для банку» (`payroll.bankRegister.export`): the
/// CSV register file of a «Виплата зарплати» through the bank, built by the
/// template on the bank account card or, failing that, in the general format,
/// in the chosen encoding, and saved as a file. A [FormDialog]: Enter moves to
/// the next field, Ctrl+Enter is «Вивантажити»; the server's rejection (an
/// employee without a card account) is shown in its banner.
class BankRegisterDialog extends ConsumerWidget {
  const BankRegisterDialog({super.key, required this.doc, required this.org});

  final String doc;
  final String org;

  @override
  Widget build(BuildContext context, WidgetRef ref) => FormDialog<String>(
    id: 'bank-register',
    title: 'Реєстр зарплатного проєкту для банку',
    org: org,
    saveLabel: 'Вивантажити',
    message:
        'У файл іде рядок на працівника: ПІБ, РНОКПП, картрахунок з картки '
        'працівника і сума. Колонки — з поля «Шаблон файла реєстру '
        'зарплатного проєкту» картки банківського рахунку, без нього — '
        // The print is the document's, under this dialog: its Ctrl+P does not
        // act here, so the text names no key.
        'загальний формат. Друкований реєстр — «Друк» документа.',
    fields: const [_encoding],
    initial: const {'encoding': 'windows-1251'},
    save: (values) async {
      // The file is saved even if the dialog has gone meanwhile.
      final saver = ref.read(payrollFileSaverProvider);
      final file = await ref
          .read(payrollApiProvider)
          .exportBankRegister(doc: doc, encoding: '${values['encoding']}');
      final saved = await saver(
        file.fileName,
        base64Decode(file.content),
        mimeType: 'text/csv',
      );
      return bankRegisterMessage(file, saved);
    },
  );
}
