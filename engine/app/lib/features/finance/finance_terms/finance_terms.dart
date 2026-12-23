import 'package:material_ui/material_ui.dart';

import '../../../core/validation/validation_errors.dart';
import '../../catalogs/catalog_extensions.dart';
import '../finance_api.dart';
import '../finance_panel.dart';

/// The fields of a contract and, once its financial kind is chosen, «Фінансові
/// умови» below them; F9 calculates the schedule from any field. The fields
/// keep their state and focus when the panel appears.
class FinanceTerms extends StatefulWidget {
  const FinanceTerms({super.key, required this.ctx, required this.fields});

  final CatalogFormContext ctx;
  final Widget fields;

  @override
  State<FinanceTerms> createState() => _FinanceTermsState();
}

class _FinanceTermsState extends State<FinanceTerms> {
  final _fields = GlobalKey(debugLabel: 'contract-fields');

  /// The messages of a calculation under the terms (`terms.<field>`).
  void _onError(Object? error) {
    if (error == null) {
      widget.ctx.onError(null);
      return;
    }
    widget.ctx.onError(
      error,
      ValidationErrors([
        for (final e in ValidationErrors.of(error).all)
          if (!e.isGeneral)
            ValidationError(message: e.message, path: [financeFieldOf(e.key)]),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ctx = widget.ctx;
    final fields = KeyedSubtree(key: _fields, child: widget.fields);
    if (!hasFinanceTerms(ctx.item.data)) return fields;
    return FinanceContractPanels(
      fields: Material(type: MaterialType.transparency, child: fields),
      data: ctx.item.data,
      contractId: ctx.item.id,
      contractName: ctx.item.display,
      org: ctx.org,
      dirty: ctx.dirty,
      onError: _onError,
    );
  }
}
