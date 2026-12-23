import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/column_policy.dart';

/// Document «Отримання в оренду» (`mod-finance`).
const leaseRecognitionDoc = 'finance.lease_recognition';

/// The currency of «Сума визнання» in an «Отримання в оренду» document for the
/// contract [contractId]. It is the currency code for a finance lease in a
/// foreign currency (the asset and the liability are recognized in the
/// contract's currency, НП(С)БО 14 розд. II п. 1); `null` for a hryvnia
/// contract and for an operating lease (the object's value in hryvnias,
/// off-balance account 01). The server gives the field no `currencyOf`: its
/// currency follows from the kind of lease.
final leaseRecognitionCurrencyProvider = FutureProvider.autoDispose
    .family<String?, String>((ref, contractId) async {
      final api = ref.watch(apiProvider);
      final contract = await api.catalogGet('contract', contractId);
      // A finance lease of the lessee.
      if (ContractFinKind.parse(contract.data['finKind']) !=
          ContractFinKind.leaseInFinance) {
        return null;
      }
      final currencyId = contract.data['currency'];
      if (currencyId is! String || currencyId.isEmpty) return null;
      final currency = await api.catalogGet('currency', currencyId);
      final code = currency.code;
      return ColumnPolicy.isNational(code) ? null : code;
    });

/// Shows «Сума визнання — у валюті договору: USD» above the form of a «Визнання
/// оренди» for a finance lease in a foreign currency; shows nothing otherwise
/// (including while the contract is being read or when it cannot be read).
class LeaseCurrencyNote extends ConsumerWidget {
  const LeaseCurrencyNote({super.key, required this.contractId});

  final String? contractId;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final id = contractId;
    if (id == null || id.isEmpty) return const SizedBox.shrink();
    final code = ref.watch(leaseRecognitionCurrencyProvider(id)).value;
    if (code == null) return const SizedBox.shrink();
    return NoticeBanner(
      key: const Key('lease-currency-note'),
      tone: StatusTone.info,
      strip: true,
      dense: true,
      text:
          'Сума визнання — у валюті договору: $code (фінансова оренда, '
          'НП(С)БО 14 розд. II п. 1)',
    );
  }
}
