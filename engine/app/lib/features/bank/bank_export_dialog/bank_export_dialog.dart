import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/models.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../bank_api.dart';
import '../bank_models.dart';

/// Opens «Вивантаження платежів у клієнт-банк» and returns the message of
/// the saved file (with the warnings of the export), or `null` when the
/// dialog was cancelled.
Future<String?> showBankExportDialog(
  BuildContext context, {
  required String org,
  required String from,
  required String to,
  String? bankAccount,
  String? bankAccountRepr,
}) => showAppDialog<String>(
  context,
  builder: (_) => BankExportDialog(
    org: org,
    from: from,
    to: to,
    bankAccount: bankAccount,
    bankAccountRepr: bankAccountRepr,
  ),
);

const _bankAccount = FieldMeta(
  name: 'bankAccount',
  label: 'Банківський рахунок',
  kind: FieldKind.ref,
  refType: 'bank_account',
  required: true,
);

const _from = FieldMeta(
  name: 'from',
  label: 'Початок періоду',
  kind: FieldKind.date,
  required: true,
);

const _to = FieldMeta(
  name: 'to',
  label: 'Кінець періоду',
  kind: FieldKind.date,
  required: true,
);

final _format = FieldMeta(
  name: 'format',
  label: 'Формат файла',
  kind: FieldKind.enum_,
  required: true,
  enumValues: [
    EnumValue(
      value: BankPaymentsExportFormat.oneC.wire,
      label: '«1С — Клієнт банку» (1CClientBankExchange)',
    ),
    EnumValue(
      value: BankPaymentsExportFormat.csv.wire,
      label: 'CSV за шаблоном банку',
      hint: 'Колонки — з поля «Шаблон CSV для клієнт-банку» картки рахунку',
    ),
  ],
);

final _encoding = FieldMeta(
  name: 'encoding',
  label: 'Кодування CSV',
  kind: FieldKind.enum_,
  enumValues: [
    EnumValue(value: 'windows-1251', label: 'windows-1251'),
    EnumValue(value: 'UTF-8', label: 'UTF-8'),
  ],
  visibleWhen: Condition.fieldIn('format', [BankPaymentsExportFormat.csv.wire]),
);

/// The message of an export: the file and how many instructions went in,
/// then the warnings, one per line, each whole ([ServerNotice.line]: the
/// message, why and what to do).
String exportMessage(PaymentsExport export, String saved) => [
  'Вивантажено платіжних інструкцій: ${export.count}. $saved',
  for (final w in export.warnings) w.line,
].join('\n');

/// «Вивантаження платежів у клієнт-банк» (`cash.bankPayments.export`): writes
/// the account's «Списання з банківського рахунку» for the period to a file
/// («1С — Клієнт банку» in windows-1251 by default, or CSV by the template on
/// the account card) and saves the file. A [FormDialog]: Enter moves to the
/// next field, Ctrl+Enter is «Вивантажити».
class BankExportDialog extends ConsumerWidget {
  const BankExportDialog({
    super.key,
    required this.org,
    required this.from,
    required this.to,
    this.bankAccount,
    this.bankAccountRepr,
  });

  final String org;
  final String from;
  final String to;
  final String? bankAccount;
  final String? bankAccountRepr;

  @override
  Widget build(BuildContext context, WidgetRef ref) => FormDialog<String>(
    id: 'bank-export',
    title: 'Вивантаження платежів у клієнт-банк',
    size: DialogSize.large,
    org: org,
    saveLabel: 'Вивантажити',
    message:
        'У файл ідуть усі «Списання з банківського рахунку» рахунку за '
        'період з реквізитами платіжної інструкції. Документ отримує стан '
        '«Вивантажено в клієнт-банк»; повторне вивантаження попереджає.',
    fields: [_bankAccount, _from, _to, _format, _encoding],
    initial: {
      'bankAccount': ?bankAccount,
      'bankAccount\$': ?bankAccountRepr,
      'from': from,
      'to': to,
      'format': BankPaymentsExportFormat.oneC.wire,
      'encoding': 'windows-1251',
    },
    save: (values) async {
      final format =
          BankPaymentsExportFormat.parse(values['format']) ??
          BankPaymentsExportFormat.oneC;
      final csv = switch (format) {
        BankPaymentsExportFormat.oneC => false,
        BankPaymentsExportFormat.csv => true,
      };
      // The file is saved even if the dialog has gone meanwhile.
      final saver = ref.read(bankFileSaverProvider);
      final api = ref.read(bankApiProvider);
      final export = await api.exportPayments(
        org: org,
        bankAccount: '${values['bankAccount']}',
        from: '${values['from']}',
        to: '${values['to']}',
        format: format,
        encoding: csv ? '${values['encoding']}' : null,
      );
      final saved = await saver(
        export.fileName,
        base64Decode(export.content),
        mimeType: csv ? 'text/csv' : 'text/plain',
      );
      // The mark means «the file was given to the bank», so it is set only
      // after the file is saved. The warnings of this file are those from
      // before the mark.
      await api.markPaymentsExported(
        org: org,
        format: format,
        documents: export.documents,
      );
      return exportMessage(export, saved);
    },
  );
}
