import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../vat_api.dart';
import '../vat_models.dart';
import '../../../core/format/plural.dart';

/// The dialogs for working with M.E.Doc: a document's ЄРПН state from the
/// receipt, the ZIP of a month's tax invoices and the import of suppliers'
/// documents.

/// The fields of a document's ЄРПН state entered from M.E.Doc
/// (`vat.erpn.record`).
final erpnRecordFields = [
  FieldMeta(
    name: 'status',
    label: 'Стан у ЄРПН',
    kind: FieldKind.enum_,
    required: true,
    defaultValue: VatErpnStatus.registered.wire,
    enumValues: [
      EnumValue(value: VatErpnStatus.registered.wire, label: 'Зареєстровано'),
      EnumValue(
        value: VatErpnStatus.suspended.wire,
        label: 'Реєстрацію зупинено',
      ),
      EnumValue(value: VatErpnStatus.rejected.wire, label: 'Не прийнято'),
    ],
  ),
  FieldMeta(
    name: 'regNumber',
    label: 'Реєстраційний номер у ЄРПН',
    kind: FieldKind.string,
    hint: 'З квитанції M.E.Doc; лише цифри. Для «Зареєстровано» обов\'язковий',
  ),
  FieldMeta(
    name: 'date',
    label: 'Дата реєстрації (квитанції)',
    kind: FieldKind.date,
    required: true,
    hint:
        'Від неї рахуються строк і штраф (п. 201.10, ст. 120¹ ПКУ); '
        'РК на зменшення зменшує зобов\'язання цією датою',
  ),
  FieldMeta(name: 'reason', label: 'Примітка', kind: FieldKind.text),
];

/// Asks for the state of [entry] in ЄРПН as M.E.Doc shows it and records it
/// (`vat.erpn.record`); field errors appear under the fields. Returns the
/// response, or `null` if cancelled.
Future<ErpnSubmitResult?> showErpnRecordDialog(
  BuildContext context, {
  required VatApi api,
  required TaxInvoiceEntry entry,
  required String today,
}) => showFormDialog<ErpnSubmitResult>(
  context,
  id: 'erpn-record',
  title: 'Стан ${entry.shortType} ${entry.number} у ЄРПН (дані M.E.Doc)',
  fields: erpnRecordFields,
  // The dialog shows what is recorded exactly as recorded (otherwise the date
  // of the document would replace the date of the receipt, and «Записати» would
  // silently overwrite it). A document not recorded yet starts as registered
  // today, or on its own date if that is later.
  initial: {
    'status': switch (entry.status) {
      VatErpnStatus.suspended || VatErpnStatus.rejected => entry.rawStatus,
      VatErpnStatus.registered ||
      VatErpnStatus.notSubmitted ||
      VatErpnStatus.awaitingBuyer ||
      null => VatErpnStatus.registered.wire,
    },
    'regNumber': ?entry.regNumber,
    'date':
        entry.registeredAt ??
        (today.compareTo(entry.date) < 0 ? entry.date : today),
  },
  saveLabel: 'Записати',
  save: (v) => api.record(
    entry.docId,
    date: '${v['date'] ?? ''}',
    status: VatErpnStatus.parse(v['status']) ?? VatErpnStatus.registered,
    regNumber: v['regNumber']?.toString().trim(),
    reason: v['reason']?.toString().trim(),
  ),
);

/// Which documents go into the ZIP for M.E.Doc.
final medocExportFields = [
  FieldMeta(
    name: 'scope',
    label: 'Документи',
    kind: FieldKind.enum_,
    required: true,
    defaultValue: RegformsExportScope.notExported.wire,
    enumValues: [
      EnumValue(
        value: RegformsExportScope.notExported.wire,
        label: 'Не вивантажені',
        hint: 'Лише ПН і РК, яких ще немає в журналі подань',
      ),
      EnumValue(
        value: RegformsExportScope.all.wire,
        label: 'Усі проведені',
        hint: 'Вивантажені раніше — тими самими файлами з журналу подань',
      ),
    ],
  ),
];

/// Asks which documents of [period] go into the ZIP and exports them
/// (`regforms.documents.export`). Returns the answer or `null` when
/// cancelled.
Future<MedocExportResult?> showMedocExportDialog(
  BuildContext context, {
  required VatApi api,
  required String org,
  required String period,
  required String periodLabel,
}) => showFormDialog<MedocExportResult>(
  context,
  id: 'medoc-export',
  title: 'ПН і РК за $periodLabel для M.E.Doc (ZIP)',
  fields: medocExportFields,
  initial: {'scope': RegformsExportScope.notExported.wire},
  saveLabel: 'Вивантажити',
  save: (v) => api.exportForMedoc(
    org,
    period,
    scope:
        RegformsExportScope.parse(v['scope']) ??
        RegformsExportScope.notExported,
  ),
);

/// Shows the documents of the M.E.Doc ZIP and what happened to each; «Зберегти
/// ZIP» saves it through [onSave].
Future<void> showMedocExportResultDialog(
  BuildContext context, {
  required MedocExportResult result,
  required Future<void> Function() onSave,
}) => showAppDialog<void>(
  context,
  builder: (context) => AppDialog(
    key: const Key('medoc-export-result'),
    title: 'Вивантаження для M.E.Doc',
    size: DialogSize.large,
    dismiss: DialogDismiss.close,
    primary: result.base64 == null
        ? null
        : DialogPrimary.button(
            key: const Key('medoc-export-save'),
            autofocus: true,
            onPressed: () async {
              await onSave();
              if (context.mounted) Navigator.of(context).pop();
            },
            icon: Icons.download_outlined,
            label: Text('Зберегти ${result.fileName}'),
          ),
    child: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(result.message, key: const Key('medoc-export-message')),
        const SizedBox(height: DsSpace.md),
        if (result.rows.isNotEmpty)
          SimpleTable(
            key: const Key('medoc-export-rows'),
            columns: const [
              SimpleColumn('Документ', width: FlexColumnWidth(2)),
              SimpleColumn('Дата', width: FixedColumnWidth(96)),
              SimpleColumn('Результат', width: FixedColumnWidth(190)),
              SimpleColumn('Файл / примітка', width: FlexColumnWidth(4)),
            ],
            rows: [
              for (final r in result.rows)
                [
                  SimpleCell('${r.typeLabel} ${r.number}'),
                  SimpleCell(Fmt.date(r.date)),
                  SimpleCell(r.outcomeLabel, emphasis: r.isError),
                  SimpleCell(
                    [?r.fileName, ?r.message].join('. '),
                    code: r.message == null,
                  ),
                ],
            ],
          ),
      ],
    ),
  ),
);

/// A file chosen for the import.
typedef ImportPick = ({String name, Uint8List bytes});

/// Opens the platform dialog for several XML / ZIP files of the DPS.
typedef IncomingFilesPicker = Future<List<ImportPick>> Function();

Future<List<ImportPick>> pickIncomingFiles() async {
  final files = await openFiles(
    acceptedTypeGroups: const [
      XTypeGroup(
        label: 'ПН і РК ДПС (*.xml, *.zip)',
        extensions: ['xml', 'zip'],
      ),
      XTypeGroup(label: 'Усі файли'),
    ],
    confirmButtonText: 'Відкрити',
  );
  return [for (final f in files) (name: f.name, bytes: await f.readAsBytes())];
}

/// Overridden in tests with files in memory.
final incomingFilesPickerProvider = Provider<IncomingFilesPicker>(
  (ref) => pickIncomingFiles,
);

/// The options for importing suppliers' files.
const incomingImportFields = [
  FieldMeta(
    name: 'registrationDate',
    label: 'Дата реєстрації в ЄРПН',
    kind: FieldKind.date,
    hint:
        'Файл ПН дати реєстрації не містить: введіть її з квитанції '
        'M.E.Doc. Без дати документи не створюються',
  ),
  FieldMeta(
    name: 'createCounterparties',
    label: 'Створити контрагентів з даних ПН',
    kind: FieldKind.bool_,
    defaultValue: false,
    hint: 'Продавець, якого немає в довіднику (за ІПН), створюється з назви, ІПН і ЄДРПОУ файлу',
  ),
  FieldMeta(
    name: 'post',
    label: 'Провести документи',
    kind: FieldKind.bool_,
    defaultValue: true,
  ),
];

/// The files of [request] checked (`vat.incomingInvoice.check`): what the
/// import does with each document.
typedef IncomingChecked = ({
  IncomingImportRequest request,
  IncomingCheckResult result,
});

/// Asks for the import options of [files] and checks the files
/// (`vat.incomingInvoice.check`; nothing is written). Returns the request with
/// the check rows, or `null` if cancelled.
Future<IncomingChecked?> showIncomingImportDialog(
  BuildContext context, {
  required VatApi api,
  required String org,
  required List<ImportPick> files,
}) => showFormDialog<IncomingChecked>(
  context,
  id: 'incoming-import',
  title:
      'Імпорт вхідних ПН і РК: ${files.length == 1 ? files.first.name : counted(files.length, 'файл', 'файли', 'файлів')}',
  fields: incomingImportFields,
  initial: const {'createCounterparties': false, 'post': true},
  saveLabel: 'Перевірити',
  save: (v) async {
    final request = IncomingImportRequest(
      files: [
        for (final f in files) (name: f.name, base64: base64Encode(f.bytes)),
      ],
      registrationDate: switch (v['registrationDate']) {
        final String d when d.isNotEmpty => d,
        _ => null,
      },
      createCounterparties: v['createCounterparties'] == true,
      post: v['post'] != false,
    );
    return (request: request, result: await api.checkIncoming(org, request));
  },
);

/// The rows of the file check: «Буде створено», already registered, waiting for
/// a counterparty or a date, errors; «Імпортувати» creates what the check
/// showed (`vat.incomingInvoice.import`). Returns what the import created, or
/// `null` if closed without importing.
Future<IncomingImportResult?> showIncomingCheckDialog(
  BuildContext context, {
  required VatApi api,
  required String org,
  required IncomingChecked checked,
}) => showAppDialog<IncomingImportResult>(
  context,
  builder: (_) => IncomingCheckDialog(api: api, org: org, checked: checked),
);

/// The dialog of [showIncomingCheckDialog].
class IncomingCheckDialog extends StatefulWidget {
  const IncomingCheckDialog({
    super.key,
    required this.api,
    required this.org,
    required this.checked,
  });

  final VatApi api;
  final String org;
  final IncomingChecked checked;

  @override
  State<IncomingCheckDialog> createState() => _IncomingCheckDialogState();
}

class _IncomingCheckDialogState extends State<IncomingCheckDialog> {
  /// The import error; the rows stay visible below it.
  Object? _banner;

  /// «Імпортувати»: creates what the check showed and closes with it.
  Future<String?> _import() async {
    setState(() => _banner = null);
    try {
      final result = await widget.api.importIncoming(
        widget.org,
        widget.checked.request,
      );
      if (mounted) Navigator.of(context).pop(result);
    } on Object catch (e) {
      if (mounted) setState(() => _banner = e);
    }
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final result = widget.checked.result;
    return ActionHost(
      actions: [
        if (result.ready > 0)
          AppAction(
            id: 'import',
            label: 'Імпортувати',
            icon: Icons.download_done_outlined,
            shortcut: AppCommands.submit,
            primary: true,
            run: _import,
          ),
      ],
      child: Builder(
        builder: (context) {
          final host = ActionHost.of(context);
          final busy = host.busy;
          return AppDialog(
            key: const Key('incoming-check'),
            title: 'Перевірка вхідних ПН і РК',
            size: DialogSize.large,
            dismissEnabled: !busy,
            // Ctrl+Enter anywhere in the dialog is the key of the host's action
            // «Імпортувати» (DialogPrimary.hostActions), and the button goes
            // through the host too, so a press while the import runs does not
            // start it again. There is no field, so the main button takes the
            // focus and Enter imports (AppDialog, «Keyboard»).
            primary: result.ready == 0
                ? null
                : DialogPrimary.hostActions(
                    buttons: ActionTarget(
                      ids: const {'import'},
                      child: BusyButton(
                        key: const Key('incoming-check-import'),
                        autofocus: true,
                        busy: host.busyId == 'import',
                        onPressed: busy
                            ? null
                            : () => unawaited(host.run('import')),
                        icon: Icons.download_done_outlined,
                        label: Text(
                          AppCommands.withKey(
                            context,
                            'Імпортувати',
                            AppCommands.submit,
                          ),
                        ),
                      ),
                    ),
                  ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_banner case final error?) ...[
                  ErrorBanner(
                    error: error,
                    onClose: () => setState(() => _banner = null),
                  ),
                  const SizedBox(height: DsSpace.lg),
                ],
                BusyBar(busy: busy),
                Text(result.message, key: const Key('incoming-check-message')),
                const SizedBox(height: DsSpace.md),
                SimpleTable(
                  key: const Key('incoming-check-rows'),
                  columns: const [
                    SimpleColumn('Документ', width: FlexColumnWidth(2)),
                    SimpleColumn('Продавець', width: FlexColumnWidth(2)),
                    SimpleColumn(
                      'Сума з ПДВ',
                      width: FixedColumnWidth(110),
                      numeric: true,
                    ),
                    SimpleColumn('Результат', width: FixedColumnWidth(160)),
                    SimpleColumn('Примітка', width: FlexColumnWidth(4)),
                  ],
                  rows: [
                    for (final r in result.rows)
                      [
                        SimpleCell(
                          r.number == null
                              ? r.file
                              : '№ ${r.number} від ${Fmt.date(r.date)}'
                                    '${r.docNumber == null ? '' : ' → ${r.docNumber}'}',
                        ),
                        SimpleCell(
                          [
                            r.counterparty ?? r.seller,
                            if (r.sellerIpn != null) 'ІПН ${r.sellerIpn}',
                          ].nonNulls.join(', '),
                        ),
                        SimpleCell(r.total == null ? '' : Fmt.amount(r.total)),
                        SimpleCell(
                          r.outcomeLabel,
                          emphasis: r.outcome == VatImportOutcome.error,
                        ),
                        SimpleCell(r.note),
                      ],
                  ],
                ),
              ],
            ),
          );
        },
      ),
    );
  }
}

/// What an import created: the registrations of the tax invoices and
/// adjustments of suppliers and the counterparties made from the files.
Future<void> showIncomingImportResultDialog(
  BuildContext context, {
  required IncomingImportResult result,
}) => showAppDialog<void>(
  context,
  builder: (context) => AppDialog(
    key: const Key('incoming-import-result'),
    title: 'Імпорт вхідних ПН і РК',
    size: DialogSize.large,
    dismiss: DialogDismiss.close,
    child: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(result.message, key: const Key('incoming-import-message')),
        if (result.counterparties.isNotEmpty) ...[
          const SizedBox(height: DsSpace.sm),
          Text(
            'Створено контрагентів: ${result.counterparties.join(', ')}',
            key: const Key('incoming-import-counterparties'),
          ),
        ],
        if (result.problems.isNotEmpty) ...[
          const SizedBox(height: DsSpace.sm),
          ServerNotices(
            key: const Key('incoming-import-problems'),
            result.problems,
            dense: true,
          ),
        ],
        const SizedBox(height: DsSpace.md),
        if (result.documents.isNotEmpty)
          SimpleTable(
            key: const Key('incoming-import-rows'),
            columns: const [
              SimpleColumn('Документ', width: FlexColumnWidth(2)),
              SimpleColumn('Постачальник', width: FlexColumnWidth(2)),
              SimpleColumn(
                'Сума з ПДВ',
                width: FixedColumnWidth(110),
                numeric: true,
              ),
              SimpleColumn('Примітка', width: FlexColumnWidth(4)),
            ],
            rows: [
              for (final d in result.documents)
                [
                  SimpleCell(
                    '${d.shortKind} № ${d.supplierNumber ?? ''} від '
                    '${Fmt.date(d.supplierDate)} → ${d.number}',
                  ),
                  SimpleCell(d.counterparty ?? ''),
                  SimpleCell(d.total == null ? '' : Fmt.amount(d.total)),
                  SimpleCell(d.note),
                ],
            ],
          ),
      ],
    ),
  ),
);
