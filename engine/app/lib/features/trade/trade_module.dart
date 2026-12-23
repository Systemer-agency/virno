import '../../core/modules/client_module.dart';
import 'trade_contributions.dart';

/// The client part of the backend module `trade` in `trade/`; listed
/// only by `lib/modules.dart`.
final tradeModule = ClientModule(
  'trade',
  label: 'Продаж і закупівля',
  contributes: tradeContributions,
);
