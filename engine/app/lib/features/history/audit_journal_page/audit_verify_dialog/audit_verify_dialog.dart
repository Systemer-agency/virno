import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/formatters.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../history_api.dart';

/// The walk of «Перевірити цілісність» so far: the operations checked and,
/// at the end, the answer of the last portion.
typedef AuditVerifyProgress = ({int checked, AuditVerify? result});

/// Runs `audit.chain.check` in portions (the server holds the database only
/// briefly for each one), from the first operation to the head or to the broken
/// one. The walk stops when nobody is listening (the dialog is closed).
final auditVerifyProvider = StreamProvider.autoDispose<AuditVerifyProgress>((
  ref,
) async* {
  final api = ref.watch(historyApiProvider);
  var checked = 0;
  int? from;
  yield (checked: 0, result: null);
  while (true) {
    final r = await api.auditVerify(fromId: from);
    checked += r.checked;
    if (!r.ok || r.nextFromId == null) {
      yield (checked: checked, result: r);
      return;
    }
    yield (checked: checked, result: null);
    from = r.nextFromId;
  }
});

/// «Перевірити цілісність»: the walk of
/// [auditVerifyProvider], the progress, then «Журнал цілісний: перевірено
/// N операцій» or where the chain is broken.
class AuditVerifyDialog extends ConsumerWidget {
  const AuditVerifyDialog({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final progress = ref.watch(auditVerifyProvider);
    final r = progress.value?.result;
    final checked = progress.value?.checked ?? 0;
    final Widget body;
    if (progress.error case final e?) {
      body = ErrorPanel(error: e, compact: true);
    } else if (r == null) {
      body = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const BusyBar(busy: true),
          const SizedBox(height: DsSpace.md),
          Text('Перевірено операцій: $checked…'),
        ],
      );
    } else if (r.ok) {
      body = Text(
        'Журнал цілісний: перевірено ${operationsText(checked)}.',
        key: const Key('audit-verify-ok'),
      );
    } else {
      body = NoticeBanner(
        key: const Key('audit-verify-broken'),
        tone: StatusTone.error,
        dense: true,
        text:
            'Порушено цілісність починаючи з операції № ${r.brokenId ?? '?'}'
            '${r.brokenAt == null ? '' : ' (${Fmt.dateTime(r.brokenAt)})'}: '
            '${r.brokenMessage ?? AuditVerify.reasonText(r.brokenReason)}. '
            'Зверніться до розробників; дані в базі не змінено.',
      );
    }
    return AppDialog(
      key: const Key('audit-verify-dialog'),
      title: 'Цілісність журналу змін',
      dismiss: DialogDismiss.close,
      dismissLabel: r == null && !progress.hasError ? 'Зупинити' : null,
      child: body,
    );
  }
}

/// «1 операцію», «4 операції», «12 операцій» (after «перевірено»).
String operationsText(int n) {
  final m10 = n % 10, m100 = n % 100;
  if (m10 == 1 && m100 != 11) return '$n операцію';
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return '$n операції';
  return '$n операцій';
}
