import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../erpn_status_chip.dart';
import '../vat_models.dart';

/// Minimum length of an explanation for a suspended tax invoice: the
/// regulator rejects empty or formal explanations.
const minExplanationLength = 20;

/// Validates the explanation text; returns a message or `null`.
String? validateExplanation(String text) {
  final t = text.trim();
  if (t.isEmpty) return 'Опишіть господарську операцію';
  if (t.length < minExplanationLength) {
    return 'Пояснення занадто коротке (щонайменше $minExplanationLength символів)';
  }
  return null;
}

/// Asks for the explanation of a suspended tax invoice. Returns the text or
/// `null` when cancelled.
Future<String?> showExplainDialog(
  BuildContext context, {
  required String number,
  String? reason,
}) => showAppDialog<String>(
  context,
  builder: (_) => _ExplainDialog(number: number, reason: reason),
);

/// The explanation field (the text the regulator reads).
const _explanationField = FieldMeta(
  name: 'text',
  label: 'Пояснення',
  kind: FieldKind.text,
  required: true,
);

class _ExplainDialog extends StatefulWidget {
  const _ExplainDialog({required this.number, this.reason});

  final String number;
  final String? reason;

  @override
  State<_ExplainDialog> createState() => _ExplainDialogState();
}

class _ExplainDialogState extends State<_ExplainDialog> {
  final _model = FormModel(fields: const [_explanationField]);
  final _form = GlobalKey<FormBuilderState>();

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  /// Ctrl+Enter, «Надіслати»: the dialog returns the text after checking it
  /// here (the server accepts any); a validation error shows under the field.
  void _submit() {
    final text = _model.values[_explanationField.name]?.toString() ?? '';
    final error = validateExplanation(text);
    if (error != null) {
      _model.errors = ValidationErrors.of(
        clientValidationError([
          FieldMessage(field: _explanationField.name, message: error),
        ]),
      );
      _form.currentState?.focusFirstError();
      return;
    }
    Navigator.of(context).pop(text.trim());
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AppDialog(
      key: const Key('explain-dialog'),
      title: 'Пояснення до зупиненої ПН ${widget.number}',
      primary: DialogPrimary.button(
        key: const Key('explain-send'),
        onPressed: _submit,
        label: Text(
          AppCommands.withKey(context, 'Надіслати', AppCommands.submit),
        ),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (widget.reason?.isNotEmpty ?? false) ...[
            Text('Підстава зупинення', style: theme.textTheme.labelLarge),
            const SizedBox(height: DsSpace.xs),
            Text(widget.reason!),
            const SizedBox(height: DsSpace.lg),
          ],
          Text(
            'Опишіть зміст операції та перелічіть підтвердні документи: '
            'договір, видаткова накладна, ТТН, банківська виписка.',
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: DsSpace.md),
          ListenableBuilder(
            listenable: _model,
            builder: (context, _) => FormBuilder(
              key: _form,
              fields: const [_explanationField],
              values: _model.values,
              errors: _model.errors,
              autofocus: _explanationField.name,
              onChanged: _model.set,
            ),
          ),
        ],
      ),
    );
  }
}

/// Shows the outcome of one `vat.erpn.submit`. Returns `true` when the user
/// wants to write an explanation right away (suspended invoices).
Future<bool> showSubmitResultDialog(
  BuildContext context, {
  required String number,
  required ErpnSubmitResult result,
}) async {
  final explain = await showAppDialog<bool>(
    context,
    builder: (context) {
      final theme = Theme.of(context);
      final late = result.daysLate > 0;
      return AppDialog(
        key: const Key('submit-result-dialog'),
        title: 'ПН $number: результат реєстрації',
        dismiss: DialogDismiss.close,
        dismissResult: false,
        actions: [
          if (result.status == VatErpnStatus.suspended)
            OutlinedButton(
              key: const Key('submit-result-explain'),
              onPressed: () => Navigator.of(context).pop(true),
              child: const Text('Надати пояснення'),
            ),
        ],
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            ErpnStatusChip(status: result.status, rawStatus: result.rawStatus),
            const SizedBox(height: DsSpace.lg),
            if (result.reason?.isNotEmpty ?? false) ...[
              Text(result.reason!),
              const SizedBox(height: DsSpace.lg),
            ],
            KeyValueList(
              items: [
                if (result.registeredAt case final at?)
                  KeyValue('Дата реєстрації', Fmt.date(at)),
                KeyValue(
                  'Граничний строк реєстрації',
                  Fmt.date(result.deadline),
                ),
                KeyValue(
                  'Запізнення',
                  late ? '${result.daysLate} дн.' : 'немає',
                  color: late ? theme.colorScheme.error : null,
                ),
                KeyValue(
                  'Штраф (ст. 120¹ ПКУ)',
                  '${Fmt.amount(result.penalty ?? '0')} грн',
                  color: late ? theme.colorScheme.error : null,
                ),
                // Which of the two applies, the warning below says.
                if (result.penaltyByScale case final byScale?)
                  KeyValue(
                    'Штраф за шкалою від суми ПДВ',
                    '${Fmt.amount(byScale)} грн',
                  ),
                if (result.seaShortage != null)
                  KeyValue(
                    'Не вистачає ліміту СЕА ПДВ',
                    '${Fmt.amount(result.seaShortage)} грн',
                    color: theme.colorScheme.error,
                  ),
              ],
            ),
            // The warnings of the call: a late registration with its penalty,
            // the tax invoice of an adjustment not registered.
            if (result.warnings.isNotEmpty) ...[
              const SizedBox(height: DsSpace.lg),
              ServerNotices(
                key: const Key('submit-result-warnings'),
                result.warnings,
                dense: true,
              ),
            ],
            if (result.seaShortage != null) ...[
              const SizedBox(height: DsSpace.lg),
              const NoticeBanner(
                tone: StatusTone.warning,
                dense: true,
                text:
                    'Поповніть електронний рахунок у СЕА ПДВ (банківський документ '
                    '«Поповнення рахунку СЕА ПДВ») і надішліть документ '
                    'повторно.',
              ),
            ],
            if (result.status == VatErpnStatus.suspended) ...[
              const SizedBox(height: DsSpace.lg),
              const NoticeBanner(
                tone: StatusTone.warning,
                dense: true,
                text:
                    'Реєстрацію зупинено. Подайте пояснення з копіями '
                    'документів, щоб розблокувати ПН.',
              ),
            ],
          ],
        ),
      );
    },
  );
  return explain ?? false;
}

/// Receipts (квитанції) of a document in ЄРПН, oldest first.
Future<void> showErpnHistoryDialog(
  BuildContext context, {
  required String title,
  required List<ErpnReceipt> receipts,
}) => showAppDialog<void>(
  context,
  builder: (context) {
    final theme = Theme.of(context);
    return AppDialog(
      key: const Key('erpn-history'),
      title: 'Квитанції ЄРПН: $title',
      dismiss: DialogDismiss.close,
      child: receipts.isEmpty
          ? const Text('Документ ще не подавали до ЄРПН.')
          : Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (final (i, r) in receipts.indexed)
                  ListTile(
                    key: Key('erpn-receipt-$i'),
                    contentPadding: EdgeInsets.zero,
                    dense: true,
                    leading: SizedBox(
                      width: 84,
                      child: Text(
                        Fmt.date(r.date),
                        style: const TextStyle(
                          fontFeatures: AppTheme.tabularFigures,
                        ),
                      ),
                    ),
                    title: Text('${r.actionLabel}: ${r.statusLabel}'),
                    subtitle: r.reason.isEmpty
                        ? null
                        : Text(r.reason, style: theme.textTheme.bodySmall),
                  ),
              ],
            ),
    );
  },
);

/// One document of a batch: «РК-000002: Відмовлено — причина»,
/// «ПН-000001: Зареєстровано 28.07.2026».
String batchResultLine(String number, ErpnSubmitResult r) {
  final at = r.registeredAt;
  final reason = r.reason ?? '';
  final label = r.status.labelOr(r.rawStatus);
  if (r.status == VatErpnStatus.registered) {
    return '$number: $label${at == null ? '' : ' ${Fmt.date(at)}'}';
  }
  return reason.isNotEmpty ? '$number: $label — $reason' : '$number: $label';
}

/// Outcome of sending several invoices at once.
class BatchSubmitOutcome {
  final results = <String, ErpnSubmitResult>{};
  final errors = <String, String>{};

  int countOf(VatErpnStatus status) =>
      results.values.where((r) => r.status == status).length;
}

Future<void> showBatchSubmitDialog(
  BuildContext context,
  BatchSubmitOutcome outcome,
) => showAppDialog<void>(
  context,
  builder: (context) {
    return AppDialog(
      key: const Key('batch-submit-dialog'),
      title: 'Надсилання ПН до ЄРПН',
      dismiss: DialogDismiss.close,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          KeyValueList(
            items: [
              KeyValue('Надіслано', '${outcome.results.length}'),
              for (final s in const [
                VatErpnStatus.registered,
                VatErpnStatus.awaitingBuyer,
                VatErpnStatus.suspended,
                VatErpnStatus.rejected,
              ])
                if (outcome.countOf(s) > 0)
                  KeyValue(s.label, '${outcome.countOf(s)}'),
            ],
          ),
          // Lists every document with its answer: a rejected one says why, so a
          // document rejected again for a different reason is not mistaken for
          // a skipped one.
          if (outcome.results.isNotEmpty) ...[
            const SizedBox(height: DsSpace.md),
            for (final e in outcome.results.entries) ...[
              Padding(
                key: Key('batch-result-${e.key}'),
                padding: const EdgeInsets.only(bottom: DsSpace.xs),
                child: Text(batchResultLine(e.key, e.value)),
              ),
              // Shows the warnings that the call returned for this document.
              if (e.value.warnings.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(bottom: DsSpace.xs),
                  child: ServerNotices(
                    key: Key('batch-warnings-${e.key}'),
                    e.value.warnings,
                    dense: true,
                  ),
                ),
            ],
          ],
          if (outcome.errors.isNotEmpty) ...[
            const SizedBox(height: DsSpace.md),
            NoticeBanner(
              key: const Key('batch-errors'),
              tone: StatusTone.error,
              dense: true,
              text: 'Не вдалося надіслати:',
              details: [
                for (final e in outcome.errors.entries) '${e.key}: ${e.value}',
              ],
            ),
          ],
        ],
      ),
    );
  },
);

/// The headline of «Сформувати ПН за період»: tax invoices and adjustments are
/// counted separately, because generating December produces the adjustments of
/// the annual recalculation, not tax invoices.
String generatedSummary(List<GeneratedDoc> created) {
  if (created.isEmpty) {
    return 'Нових податкових накладних і розрахунків коригування не створено.';
  }
  final invoices = created.where((g) => g.doc.type == 'vat.tax_invoice').length;
  final adjustments = created.length - invoices;
  final parts = [
    if (invoices > 0) 'податкових накладних: $invoices',
    if (adjustments > 0) 'розрахунків коригування: $adjustments',
  ];
  return 'Створено ${parts.join(', ')}';
}

/// Result of «Сформувати ПН за період». Returns the document to open, if the
/// user picked one.
Future<Document?> showGenerateResultDialog(
  BuildContext context, {
  required String periodLabel,
  required GenerateResult result,
}) => showAppDialog<Document>(
  context,
  builder: (context) {
    return AppDialog(
      key: const Key('generate-result-dialog'),
      title: 'Формування ПН: $periodLabel',
      dismiss: DialogDismiss.close,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(generatedSummary(result.created), style: DsText.strong(context)),
          // What the run warns about (a tax invoice without goods, goods
          // guessed from the sale, a continuous supply): before the list, so
          // it is read before a document is opened.
          if (result.warnings.isNotEmpty) ...[
            const SizedBox(height: DsSpace.sm),
            ServerNotices(
              key: const Key('generated-warnings'),
              result.warnings,
              dense: true,
            ),
          ],
          // Notes that these are drafts to review (УКТЗЕД, quantities): an
          // adjustment to a tax invoice of the same run shows «ПН … ще не
          // проведена» until the invoice is posted.
          if (result.created.any((g) => !g.doc.isPosted))
            Text(
              key: const Key('generated-drafts-note'),
              'Документи створено чернетками: перевірте їх. «Надіслати всі '
              'неподані» (${AppCommands.byInput(context, keys: 'або F7 на рядку', touch: 'або «Надіслати в ЄРПН» рядка')}) '
              'проведе й надішле їх — податкові накладні раніше за розрахунки '
              'коригування до них.',
            ),
          for (final GeneratedDoc(doc: d, :signedTotal, :signedVat)
              in result.created)
            ListTile(
              key: Key('generated-${d.id}'),
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.receipt_long_outlined, size: 18),
              title: Text(
                '${d.number ?? 'Без номера'} від ${Fmt.date(d.date)}',
              ),
              subtitle: Text(
                [
                  d.partyName(),
                  // The sums with the sign of the server: «−» of a decreasing
                  // adjustment, as the registry.
                  if (signedTotal != null) '${Fmt.amount(signedTotal)} грн',
                  if (signedVat != null) 'ПДВ ${Fmt.amount(signedVat)}',
                ].where((s) => s.isNotEmpty).join(' • '),
              ),
              trailing: TextButton(
                onPressed: () => Navigator.of(context).pop(d),
                child: const Text('Відкрити'),
              ),
            ),
          if (result.skipped.isNotEmpty) ...[
            const SizedBox(height: DsSpace.lg),
            Text(
              'Пропущено',
              style: SectionTitle.styleOf(context, minor: true),
            ),
            const SizedBox(height: DsSpace.xs),
            for (final s in result.skipped)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: DsSpace.xxs),
                child: Text(
                  s.subject.isEmpty
                      ? '• ${s.reason}'
                      : '• ${s.subject}: ${s.reason}',
                ),
              ),
          ],
        ],
      ),
    );
  },
);

/// A document the submission to ЄРПН names: its [number] and whether it is
/// an adjustment calculation (РК) or a tax invoice (ПН).
typedef ErpnDocRef = ({String number, bool adjustment});

/// Names the documents in the accusative case required by «… ще не проведено»:
/// «Податкову накладну ПН-1», «Розрахунки коригування РК-2, РК-3», «Податкову
/// накладну ПН-1 і розрахунок коригування РК-2» (an adjustment is not a tax
/// invoice).
String erpnDocsPhrase(List<ErpnDocRef> docs, {bool capital = true}) {
  final invoices = [
    for (final d in docs)
      if (!d.adjustment) d.number,
  ];
  final adjustments = [
    for (final d in docs)
      if (d.adjustment) d.number,
  ];
  final parts = [
    if (invoices.isNotEmpty)
      '${invoices.length > 1 ? 'податкові накладні' : 'податкову накладну'} '
          '${invoices.join(', ')}',
    if (adjustments.isNotEmpty)
      '${adjustments.length > 1 ? 'розрахунки коригування' : 'розрахунок коригування'} '
          '${adjustments.join(', ')}',
  ];
  final text = parts.join(' і ');
  if (!capital || text.isEmpty) return text;
  return text[0].toUpperCase() + text.substring(1);
}

/// «їх» / «її» / «його» for [docs].
String _them(List<ErpnDocRef> docs) => docs.length > 1
    ? 'їх'
    : docs.single.adjustment
    ? 'його'
    : 'її';

/// «ПН», «РК», «ПН і РК» for [docs].
String _shortTypes(List<ErpnDocRef> docs) => [
  if (docs.any((d) => !d.adjustment)) 'ПН',
  if (docs.any((d) => d.adjustment)) 'РК',
].join(' і ');

/// Asks whether to post the [drafts] before sending them to ЄРПН, which accepts
/// only posted documents. [locked] are the drafts dated in the locked period
/// (up to [lockDate]): they cannot be posted, so the dialog says up front that
/// they will be neither posted nor sent and offers to send only the rest
/// (otherwise «Провести і надіслати» would end in two `PERIOD_LOCKED`
/// rejections). [others] is the number of posted documents sent with them. If
/// nothing is left to send, the dialog only explains and returns `false`.
Future<bool> showPostBeforeSubmitDialog(
  BuildContext context, {
  required List<ErpnDocRef> drafts,
  List<ErpnDocRef> locked = const [],
  String? lockDate,
  int others = 0,
}) {
  final lockedText = locked.isEmpty
      ? ''
      : '${erpnDocsPhrase(locked)} — у закритому періоді'
            '${lockDate == null ? '' : ' (дата заборони змін ${Fmt.date(lockDate)})'}: '
            '${_them(locked)} не буде проведено й надіслано. Щоб надіслати, '
            'відкрийте період або змініть дату заборони змін.';
  final draftsText = drafts.isEmpty
      ? ''
      : '${erpnDocsPhrase(drafts)} ще не проведено. До ЄРПН надсилають лише '
            'проведені документи: ${_them(drafts)} буде проведено, а потім '
            'надіслано.';
  if (drafts.isEmpty && others == 0) {
    return showAppDialog<bool>(
      context,
      builder: (context) => AppDialog(
        key: const Key('submit-nothing-dialog'),
        title: 'Немає що надіслати',
        dismiss: DialogDismiss.close,
        dismissResult: false,
        child: Text(lockedText, key: const Key('submit-nothing-message')),
      ),
    ).then((v) => v ?? false);
  }
  final many = drafts.length > 1;
  return showConfirmDialog(
    context,
    key: const Key('post-before-submit'),
    title: drafts.isEmpty
        ? 'Надіслати решту?'
        : many
        ? 'Провести чернетки ${_shortTypes(drafts)}?'
        : 'Провести чернетку ${_shortTypes(drafts)}?',
    message: [lockedText, draftsText].where((t) => t.isNotEmpty).join('\n\n'),
    confirmLabel: locked.isEmpty
        ? 'Провести і надіслати'
        : drafts.isEmpty
        ? 'Надіслати решту'
        : 'Провести і надіслати решту',
    confirmKey: const Key('post-before-submit-ok'),
  );
}
