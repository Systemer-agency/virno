import '../../core/modules/client_module.dart';
import 'profit_tax_contributions.dart';

/// The client part of the backend module `closing` (mod-closing: the profit
/// tax, `profitTax.*`, and the closing journal), in `profit_tax/`; only
/// `lib/modules.dart` lists it. Closing months and years (`closing.*`) belongs
/// to the engine, and its page lives in `closing/`.
final profitTaxModule = ClientModule(
  'closing',
  label: 'Закриття періоду',
  contributes: profitTaxContributions,
);
