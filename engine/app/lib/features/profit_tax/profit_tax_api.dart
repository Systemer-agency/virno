import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import 'profit_tax_models.dart';

/// Typed calls of the `profitTax.*` methods of the `closing` module
/// (mod-closing): a year's profit tax regime and the loss of previous years.
/// «Записати» and «Брати з обліку» for the previous year's income follow the
/// caller's verdict for `profitTax.priorYearIncome.set` (`methodPermit`).
const priorYearIncomeSetMethod = 'profitTax.priorYearIncome.set';

/// `profitTax.taxLoss.set`: «Записати» and «Видалити» of the loss.
const taxLossSetMethod = 'profitTax.taxLoss.set';

class ProfitTaxApi {
  const ProfitTaxApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, JsonMap params) async =>
      asJsonMap(await rpc.call(method, params), method);

  /// Profit tax regime of [year]: income of the previous year, the
  /// 40 млн грн limit, the period and the differences in force (ПКУ
  /// пп. 134.1.1, п. 137.4, 137.5).
  Future<ProfitTaxRegime> profitTaxRegime(String org, int year) async =>
      ProfitTaxRegime.fromJson(
        await _map('profitTax.regime.get', {'org': org, 'year': year}),
      );

  /// Enters the income of `year − 1` (line 2280 of form 2); `null` removes the
  /// entered value, so the ledger is used again. The command returns only what
  /// it wrote; the regime is re-read with [profitTaxRegime].
  Future<void> setPriorYearIncome(String org, int year, String? amount) async {
    await _map(priorYearIncomeSetMethod, {
      'org': org,
      'year': year,
      'amount': ?amount,
    });
  }

  /// The negative taxable object of previous years on 1 January of [year]
  /// (ПКУ п. 140.4.4).
  Future<TaxLossState> taxLoss(String org, int year) async =>
      TaxLossState.fromJson(
        await _map('profitTax.taxLoss.get', {'org': org, 'year': year}),
      );

  /// Enters the loss on 1 January; `0` removes the entered value. The
  /// command answers only what it wrote: the state is read again with
  /// [taxLoss].
  Future<void> setTaxLoss(String org, int year, String amount) async {
    await _map(taxLossSetMethod, {'org': org, 'year': year, 'amount': amount});
  }
}

final profitTaxApiProvider = Provider<ProfitTaxApi>(
  (ref) => ProfitTaxApi(ref.watch(rpcProvider)),
);
