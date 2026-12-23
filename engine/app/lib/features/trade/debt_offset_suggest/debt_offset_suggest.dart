import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../documents/document_editor.dart';
import '../../../core/ui/error_view/error_view.dart';

/// Document type of a debt offset (mod-trade).
const debtOffsetType = 'trade.debt_offset';

/// A contract with a debt (`trade.debtOffset.calculate` → `customer[]` /
/// `supplier[]`).
class ContractDebt {
  const ContractDebt({
    required this.contract,
    required this.name,
    required this.debt,
  });

  factory ContractDebt.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ContractDebt(
      contract: r.stringOr('contract', ''),
      name: r.stringOr(r'contract$', ''),
      debt: r.optString('debt') ?? '0.00',
    );
  }

  final String contract;
  final String name;
  final String debt;
}

/// `trade.debtOffset.calculate`: mutual debts with a counterparty in UAH
/// contracts and the largest possible offset.
class DebtOffsetSuggestion {
  const DebtOffsetSuggestion({
    required this.customer,
    required this.supplier,
    this.customerContract,
    this.supplierContract,
    this.amount,
  });

  factory DebtOffsetSuggestion.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final s = r.optMap('suggestion');
    final sr = s == null ? null : JsonReader(s);
    return DebtOffsetSuggestion(
      customer: [
        for (final j in r.mapList('customer')) ContractDebt.fromJson(j),
      ],
      supplier: [
        for (final j in r.mapList('supplier')) ContractDebt.fromJson(j),
      ],
      customerContract: sr?.optString('customerContract'),
      supplierContract: sr?.optString('supplierContract'),
      amount: sr?.optString('amount'),
    );
  }

  /// Contracts where the counterparty owes us, largest debt first.
  final List<ContractDebt> customer;

  /// Contracts where we owe the counterparty, largest debt first.
  final List<ContractDebt> supplier;
  final String? customerContract;
  final String? supplierContract;
  final String? amount;

  bool get hasSuggestion =>
      customerContract != null && supplierContract != null && amount != null;

  String _name(List<ContractDebt> list, String? id) =>
      list.where((c) => c.contract == id).map((c) => c.name).firstOrNull ?? '';

  String get customerContractName => _name(customer, customerContract);
  String get supplierContractName => _name(supplier, supplierContract);
}

/// «Підібрати суму заліку» of a debt offset: asks the server for the mutual
/// debts with the document's counterparty on its date and, once the user
/// confirms, fills in both contracts and the largest possible amount (the
/// document is not saved).
Future<void> suggestDebtOffset(
  BuildContext context, {
  required Rpc rpc,
  required DocumentEditor editor,
}) async {
  final doc = editor.doc;
  final party = editor.meta.settlingParty;
  if (doc == null || party == null) return;
  // The party of the offset deal: the contracts and debts are this party's.
  final counterparty = doc.header[party.name]?.toString() ?? '';
  if (counterparty.isEmpty) {
    showSnack(context, 'Спершу заповніть «${party.label}»');
    return;
  }
  final DebtOffsetSuggestion suggestion;
  try {
    suggestion = DebtOffsetSuggestion.fromJson(
      asJsonMap(
        await rpc.call('trade.debtOffset.calculate', {
          'org': doc.org,
          'counterparty': counterparty,
          'date': doc.date,
        }),
        'trade.debtOffset.calculate',
      ),
    );
  } on Object catch (e) {
    if (context.mounted) _showError(context, e);
    return;
  }
  if (!context.mounted) return;
  final apply = await showAppDialog<bool>(
    context,
    builder: (context) => _SuggestionDialog(
      counterparty: doc.header[party.reprKey]?.toString() ?? '',
      date: doc.date,
      suggestion: suggestion,
    ),
  );
  if (apply != true || !suggestion.hasSuggestion) return;
  editor
    ..setHeader(
      'customerContract',
      suggestion.customerContract,
      repr: suggestion.customerContractName,
      commit: false,
    )
    ..setHeader(
      'supplierContract',
      suggestion.supplierContract,
      repr: suggestion.supplierContractName,
      commit: false,
    )
    ..setHeader('amount', suggestion.amount, commit: true);
}

void _showError(BuildContext context, Object error) {
  showErrorSnack(context, error);
}

class _SuggestionDialog extends StatelessWidget {
  const _SuggestionDialog({
    required this.counterparty,
    required this.date,
    required this.suggestion,
  });

  final String counterparty;
  final String date;
  final DebtOffsetSuggestion suggestion;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    Widget side(String title, List<ContractDebt> debts, String empty) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(title, style: SectionTitle.styleOf(context, minor: true)),
        if (debts.isEmpty)
          Text(
            empty,
            style: TextStyle(color: theme.colorScheme.onSurfaceVariant),
          )
        else
          for (final d in debts)
            Row(
              children: [
                Expanded(child: Text(d.name)),
                Text(
                  Fmt.amount(d.debt),
                  style: const TextStyle(fontFeatures: AppTheme.tabularFigures),
                ),
              ],
            ),
      ],
    );
    return AppDialog(
      key: const Key('debt-offset-suggestion'),
      title:
          'Взаємні борги${counterparty.isEmpty ? '' : ': $counterparty'} на '
          '${Fmt.date(date)}',
      dismiss: suggestion.hasSuggestion
          ? DialogDismiss.cancel
          : DialogDismiss.close,
      dismissResult: false,
      primary: suggestion.hasSuggestion
          ? DialogPrimary.button(
              key: const Key('debt-offset-apply'),
              autofocus: true,
              onPressed: () => Navigator.of(context).pop(true),
              label: const Text('Заповнити документ'),
            )
          : null,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          side(
            'Контрагент винен нам (361)',
            suggestion.customer,
            'Боргу покупця немає',
          ),
          const SizedBox(height: DsSpace.lg),
          side(
            'Ми винні контрагенту (631)',
            suggestion.supplier,
            'Боргу перед постачальником немає',
          ),
          const SizedBox(height: DsSpace.xl),
          Text(
            suggestion.hasSuggestion
                ? 'Найбільша сума заліку: '
                      '${Fmt.amount(suggestion.amount)} грн '
                      '(${suggestion.customerContractName} ↔ '
                      '${suggestion.supplierContractName})'
                : 'Зарахувати нічого: для заліку потрібні зустрічні борги '
                      'в гривневих договорах.',
            key: const Key('debt-offset-summary'),
            style: const TextStyle(fontWeight: DsFontWeight.strong),
          ),
        ],
      ),
    );
  }
}
