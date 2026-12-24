import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../shell/routes.dart';
import 'embedded_report.dart';
import 'report_logic.dart';

/// Key of a report formed for the session: organization, working period and
/// extra scalar parameters as a query string (`store=…&division=…`); a string
/// keeps the key comparable by value.
typedef PeriodReportKey = ({
  String org,
  Period period,
  String code,
  String extra,
});

/// The parameters a report of [key] is formed with: the session values the
/// report declares (`org`, `period`, `from`/`to`, `year`) plus the extra
/// ones.
JsonMap periodReportParamsFor(ReportMeta? meta, PeriodReportKey key) {
  final params = meta == null
      ? <String, Object?>{
          'org': key.org,
          'period': key.period.toString(),
          'from': key.period.fromIso,
          'to': key.period.toIso,
        }
      : {
          for (final e in defaultReportParams(
            meta,
            org: key.org,
            period: key.period,
          ).entries)
            if (!e.key.endsWith(r'$')) e.key: e.value,
        };
  if (key.extra.isNotEmpty) {
    params.addAll(Uri.splitQueryString(key.extra));
  }
  return params;
}

typedef FormedPeriodReport = ({JsonMap params, ReportResult result});

final periodReportProvider = FutureProvider.autoDispose
    .family<FormedPeriodReport, PeriodReportKey>((ref, key) async {
      // Posted or changed documents change the report: form it again.
      reloadOnChanges(ref, (c) => c.isDocument || c.entity == '*');
      final meta = await ref.watch(reportMetaProvider(key.code).future);
      final params = periodReportParamsFor(meta, key);
      final result = await ref.watch(apiProvider).reportRun(key.code, params);
      return (params: params, result: result);
    });

/// A module report formed for the working period inside a special screen,
/// with a link to the same report in the generic viewer (parameters,
/// variants, PDF).
class PeriodReportView extends ConsumerWidget {
  const PeriodReportView({
    super.key,
    required this.reportKey,
    this.autofocus = false,
  });

  final PeriodReportKey reportKey;
  final bool autofocus;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final value = ref.watch(periodReportProvider(reportKey));
    return Padding(
      padding: DsPage.body,
      child: AsyncView<FormedPeriodReport>(
        value: value,
        onRetry: () => ref.invalidate(periodReportProvider(reportKey)),
        data: (r) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(
              child: EmbeddedReport(
                key: ValueKey('embedded-${reportKey.code}'),
                code: reportKey.code,
                params: r.params,
                result: r.result,
                autofocus: autofocus,
              ),
            ),
            Align(
              alignment: Alignment.centerRight,
              child: TextButton.icon(
                key: Key('open-report-${reportKey.code}'),
                onPressed: () => context.push(
                  AppRoutes.report(
                    reportKey.code,
                    params: {
                      for (final e in r.params.entries)
                        if (e.value is String || e.value is num) e.key: e.value,
                    },
                    run: true,
                  ),
                ),
                icon: const Icon(Icons.open_in_new),
                label: const Text('Відкрити у звітах (параметри, PDF)'),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
