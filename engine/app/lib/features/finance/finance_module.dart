import '../../core/modules/client_module.dart';
import 'finance_contributions.dart';

/// The client part of the backend module `finance` in `finance/`; listed
/// only by `lib/modules.dart`.
final financeModule = ClientModule(
  'finance',
  label: 'Кредити, депозити й оренда',
  contributes: financeContributions,
);
