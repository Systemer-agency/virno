import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../diia_city_api.dart';

/// Opens «Податковий борг» for [period] of [org], prefilled from [record].
/// Returns `true` when the mark was saved or removed.
Future<bool> showDiiaCityTaxDebtDialog(
  BuildContext context, {
  required String org,
  required Period period,
  DiiaCityCompliance? record,
}) async =>
    await showAppDialog<Period>(
      context,
      builder: (_) =>
          DiiaCityTaxDebtDialog(org: org, period: period, record: record),
    ) !=
    null;

const _taxDebt = FieldMeta(
  name: 'taxDebt',
  label:
      'Податковий борг понад 10 мінімальних заробітних плат довше 30 днів '
      '(п. 10 ч. 2 ст. 5 Закону № 1667-IX)',
  kind: FieldKind.bool_,
);

const _comment = FieldMeta(
  name: 'comment',
  label: 'Підстава',
  kind: FieldKind.text,
  hint: 'Інтегрована картка платника, довідка ДПС або інший документ',
);

/// The tax debt mark of a month (`payroll.diiaCityTaxDebt.set`): the program
/// does not keep the settlements with the budget, so the accountant states the
/// debt of п. 10 ч. 2 ст. 5 Закону № 1667-IX with its ground. The mark takes
/// away the month's minimum contribution (ч. 14¹ ст. 8 Закону № 2464-VI) and
/// leaves the PDFO of 5 %. Unticking it removes the mark. A [FormDialog]: Enter
/// moves to the next field, Ctrl+Enter is «Записати».
class DiiaCityTaxDebtDialog extends ConsumerWidget {
  const DiiaCityTaxDebtDialog({
    super.key,
    required this.org,
    required this.period,
    this.record,
  });

  final String org;
  final Period period;
  final DiiaCityCompliance? record;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final r = record;
    return FormDialog<Period>(
      id: 'diia-tax-debt',
      title: 'Податковий борг: ${period.label}',
      size: DialogSize.large,
      message:
          'За місяць з податковим боргом мінімальний страховий внесок не '
          'застосовується: крок закриття «Перевірка вимог Дія Сіті» '
          'донарахує ЄСВ спеціалістів з фактичної бази (ч. 14¹, ч. 5 ст. 8 '
          'Закону № 2464-VI); ставка ПДФО 5 % лишається. Зніміть позначку, '
          'щоб її прибрати, і повторіть закриття місяця.',
      fields: const [_taxDebt, _comment],
      initial: {
        'taxDebt': r?.taxDebt ?? true,
        'comment': r?.taxDebtComment ?? '',
      },
      save: (values) async {
        final api = ref.read(diiaCityApiProvider);
        if (values['taxDebt'] == true) {
          await api.setTaxDebt(
            org,
            period,
            comment: '${values['comment'] ?? ''}'.trim(),
          );
        } else {
          await api.clearTaxDebt(org, period);
        }
        return period;
      },
    );
  }
}
