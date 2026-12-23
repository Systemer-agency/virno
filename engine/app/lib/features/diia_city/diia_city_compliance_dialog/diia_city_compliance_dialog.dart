import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../diia_city_api.dart';

/// Opens «Відповідність вимогам вручну» for [period] of [org], prefilled
/// from [record]. Returns `true` when the manual record was saved.
Future<bool> showDiiaCityComplianceDialog(
  BuildContext context, {
  required String org,
  required Period period,
  DiiaCityCompliance? record,
}) async =>
    await showAppDialog<Period>(
      context,
      builder: (_) =>
          DiiaCityComplianceDialog(org: org, period: period, record: record),
    ) !=
    null;

const _avgPayOk = FieldMeta(
  name: 'avgPayOk',
  label:
      'Середньомісячна винагорода спеціалістів не менша за встановлену '
      '(п. 2 ч. 1 ст. 5 Закону № 1667-IX)',
  kind: FieldKind.bool_,
);

const _headcountOk = FieldMeta(
  name: 'headcountOk',
  label:
      'Кількість спеціалістів не менша за встановлену '
      '(п. 3 ч. 1 ст. 5 Закону № 1667-IX)',
  kind: FieldKind.bool_,
);

const _comment = FieldMeta(
  name: 'comment',
  label: 'Підстава',
  kind: FieldKind.text,
  required: true,
  hint: 'Дані Мінцифри або інший документ, що підтверджує ознаки',
);

/// A month's manual record in the compliance register
/// (`payroll.diiaCityCompliance.set`): the two requirements of ст. 5 Закону
/// № 1667-IX as Мінцифри confirmed them, and the basis. The closing step
/// «Перевірка вимог Дія Сіті» takes these marks and does not overwrite the
/// record. A [FormDialog]: Enter moves to the next field, Ctrl+Enter is
/// «Записати».
class DiiaCityComplianceDialog extends ConsumerWidget {
  const DiiaCityComplianceDialog({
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
      id: 'diia-compliance',
      title: 'Відповідність вимогам вручну: ${period.label}',
      size: DialogSize.large,
      message:
          'Крок закриття «Перевірка вимог Дія Сіті» візьме ці ознаки й не '
          'перезапише запис; донарахування за місяць, у якому вимоги '
          'виконано, не робиться. Зняти ручний запис — '
          '${AppCommands.byInput(context, keys: 'Del у таблиці місяців', touch: 'кнопка «Зняти ручний запис» місяця')}.',
      fields: const [_avgPayOk, _headcountOk, _comment],
      initial: {
        'avgPayOk': r?.avgPayOk ?? true,
        'headcountOk': r?.headcountOk ?? true,
        'comment': r?.manual == true ? r!.comment : '',
      },
      save: (values) async {
        await ref
            .read(diiaCityApiProvider)
            .setCompliance(
              org,
              period,
              avgPayOk: values['avgPayOk'] == true,
              headcountOk: values['headcountOk'] == true,
              comment: '${values['comment'] ?? ''}'.trim(),
            );
        return period;
      },
    );
  }
}
