import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/decimal.dart';
import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/server_permits.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../shell/routes.dart';
import '../regforms/regform_slots.dart';
import 'vat_api.dart';
import 'vat_models.dart';

/// Document type of «Уточнюючий розрахунок з ПДВ».
const vatCorrectionType = 'vat.correction';

/// The lines the banner names first: the liability, the carry forward, the
/// negative value and the refund (the ones a clarifying calculation is about),
/// followed by the rest in the order of the return.
const _keyLines = ['18', '21', '19', '20.2'];

/// `+2 000,00` / `−500,00`.
String signedAmount(Decimal d) => d.isNegative
    ? '−${Fmt.amount((-d).toString())}'
    : '+${Fmt.amount(d.toString())}';

/// Formats «р. 18 +2 000,00, р. 21 −500,00»: at most [max] changed lines, the
/// key ones first; the rest are only counted («і ще 2»).
String vatFiledDiffText(VatFiledInfo filed, {int max = 3}) {
  final changed = [
    for (final d in filed.diff)
      if (!d.change.isZero) d,
  ];
  int rank(VatLineDiff d) {
    final i = _keyLines.indexOf(d.code);
    return i < 0 ? _keyLines.length : i;
  }

  final ordered = [...changed]
    ..sort((a, b) {
      final r = rank(a).compareTo(rank(b));
      return r != 0 ? r : changed.indexOf(a).compareTo(changed.indexOf(b));
    });
  final shown = [
    for (final d in ordered.take(max)) 'р. ${d.code} ${signedAmount(d.change)}',
  ];
  final rest = ordered.length - shown.length;
  return [...shown, if (rest > 0) 'і ще $rest'].join(', ');
}

/// «Дані за вересень 2026 змінилися після подання 20.10.2026: р. 18
/// +2 000,00».
String vatFiledBannerText(Period period, VatFiledInfo filed) {
  final diff = vatFiledDiffText(filed);
  final on = switch (filed.filedAt) {
    final d? when d.isNotEmpty => ' ${Fmt.date(d)}',
    _ => '',
  };
  final head =
      'Дані за ${period.label.toLowerCase()} змінилися після подання$on';
  return diff.isEmpty ? '$head.' : '$head: $diff.';
}

/// Opens a new «Уточнюючий розрахунок з ПДВ» for [period] of [org] in the
/// generic document form (the new document route, with the draft passed as
/// `extra`). The draft comes from `doc.new` (dated by the server: the day of
/// filing), has the period filled in and is computed by `doc.recalculate`.
Future<void> openNewVatCorrection(
  BuildContext context,
  WidgetRef ref, {
  required String org,
  required String period,
}) async {
  final api = ref.read(apiProvider);
  try {
    var doc = await api.docNew(vatCorrectionType, org);
    doc = doc.withHeaderValue('period', period);
    try {
      doc = await api.docRecalc(doc, changed: const ['period']);
    } on Object {
      // The form computes the lines on save and shows the error there.
    }
    if (!context.mounted) return;
    unawaited(
      context.push(AppRoutes.newDocument(vatCorrectionType), extra: doc),
    );
  } on Object catch (e) {
    if (context.mounted) showErrorSnack(context, e);
  }
}

/// A warning over a VAT return whose books changed after it was filed. It shows
/// the changed lines and what to file according to `vat.correctionPlan.get`:
/// «Скласти уточнюючий розрахунок» (a new `vat.correction` for the period),
/// «Звітна нова» before the deadline ([onNewReturn]), or nothing when the plan
/// says so. Nothing is shown if the period was not filed or nothing differs.
class VatFiledBanner extends ConsumerWidget {
  const VatFiledBanner({
    super.key,
    required this.org,
    required this.period,
    required this.filed,
    required this.onNewReturn,
    this.strip = false,
  });

  final String org;
  final Period period;
  final VatFiledInfo? filed;

  /// «Звітна нова»: exports the return in the state «звітний новий».
  final VoidCallback onNewReturn;
  final bool strip;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final f = filed;
    if (f == null || !f.differs) return const SizedBox.shrink();
    final key = (org: org, period: period.toString());
    // If no plan can be made (an older server), the warning has no button.
    final plan = ref.watch(vatCorrectionPlanProvider(key)).value;
    // «Створення» of the clarifying calculation.
    final create = createDocumentPermit(ref, vatCorrectionType);
    final banner = NoticeBanner(
      key: const Key('vat-filed-banner'),
      tone: StatusTone.warning,
      strip: strip,
      text: vatFiledBannerText(period, f),
      actions: [
        if (plan?.action == VatCorrectionAction.correction)
          Tooltip(
            message: create.reason ?? '',
            child: TextButton(
              key: const Key('vat-filed-correction'),
              onPressed: create.isAllowed
                  ? () => unawaited(
                      openNewVatCorrection(
                        context,
                        ref,
                        org: org,
                        period: period.toString(),
                      ),
                    )
                  : null,
              child: const Text('Скласти уточнюючий розрахунок'),
            ),
          )
        else if (plan?.action == VatCorrectionAction.new_)
          TextButton(
            key: const Key('vat-filed-new'),
            onPressed: onNewReturn,
            child: const Text('Звітна нова'),
          ),
      ],
    );
    // Shows what the plan reports besides its action (`notes` of
    // `vat.correctionPlan.get`): a chain of corrections, a payment shortfall, a
    // correction routed to another month.
    final notes = plan?.notes ?? const [];
    if (notes.isEmpty) return banner;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        banner,
        ServerNotices(
          key: const Key('vat-correction-plan-notes'),
          notes,
          strip: strip,
          dense: true,
        ),
      ],
    );
  }
}

/// The forms of the VAT return (J0200126, F0200126 for an individual).
const _vatReturnForms = {'J0200126', 'F0200126'};

/// The month of the VAT return package in [ctx]: the package warns when its
/// books changed after it was filed. `null` for another form, a period that is
/// not a month or a form generated for a document.
Period? vatReturnPeriod(RegformContext ctx) {
  final p = ctx.period;
  if (ctx.docId != null ||
      p.kind != RegformPeriodKind.month ||
      !_vatReturnForms.contains(ctx.form.code)) {
    return null;
  }
  return Period(p.year, p.month);
}

/// [VatFiledBanner] for the VAT return of [period]: the books differ from the
/// filed return; «Звітна нова» switches the package to «Звітний новий». Shows
/// nothing while the return loads or when it cannot be built.
class VatReturnFiled extends ConsumerWidget {
  const VatReturnFiled({
    super.key,
    required this.org,
    required this.period,
    required this.onNewReturn,
  });

  final String org;
  final Period period;
  final VoidCallback onNewReturn;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final d = ref
        .watch(vatDeclarationProvider((org: org, period: period.toString())))
        .value;
    if (!(d?.filed?.differs ?? false)) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.fromLTRB(DsSpace.xl, DsSpace.md, DsSpace.xl, 0),
      child: VatFiledBanner(
        org: org,
        period: period,
        filed: d!.filed,
        onNewReturn: onNewReturn,
      ),
    );
  }
}
