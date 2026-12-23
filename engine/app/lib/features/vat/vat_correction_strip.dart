import 'package:material_ui/material_ui.dart';

import '../../core/format/decimal.dart';
import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/models/models.dart';
import '../../core/ui/ds/ds.dart';
import 'vat_filed_banner.dart';

/// What a «Уточнюючий розрахунок з ПДВ» comes to, shown over its form: the
/// underpayment or overpayment, the fine with its rate and basis, the forecast
/// interest, and what happens to the difference of line 21. In «ланцюжок» mode
/// it also lists the periods that need a calculation, and «Створити» opens a
/// new one for the first of them ([onCreate] with `YYYY-MM`).
///
/// The values are read-only header fields that the server computes on every
/// save; nothing is shown until they are computed.
class VatCorrectionStrip extends StatelessWidget {
  const VatCorrectionStrip({
    super.key,
    required this.doc,
    required this.onCreate,
  });

  final Document doc;
  final ValueChanged<String> onCreate;

  static Decimal _amount(Object? v) =>
      Decimal.tryParse(v?.toString() ?? '') ?? Decimal.zero;

  @override
  Widget build(BuildContext context) {
    final h = doc.header;
    final mode = VatCarryMode.parse(h['carryMode']);
    if (mode == null) return const SizedBox.shrink();
    final under = _amount(h['underpayment']);
    final over = _amount(h['overpayment']);
    final penalty = _amount(h['penalty']);
    final interest = h['interestForecast'];
    final affected = [
      for (final p in (h['affectedPeriods']?.toString() ?? '').split(','))
        ?Period.tryParse(p.trim()),
    ];
    final parts = <String>[
      if (under > Decimal.zero)
        'Недоплата ${Fmt.amount(under.toString())} грн'
      else if (over > Decimal.zero)
        'Переплата ${Fmt.amount(over.toString())} грн'
      else
        'Сума податку до сплати не змінюється',
      'штраф ${Fmt.amount(penalty.toString())} грн'
          '${h['penaltyRate'] == null ? '' : ' (${Fmt.percent(h['penaltyRate'])})'}',
      if (interest != null)
        'прогноз пені ${Fmt.amount(interest.toString())} грн (нараховує ДПС)',
    ];
    final note = h['penaltyNote']?.toString() ?? '';
    final chain = mode == VatCarryMode.chain && affected.isNotEmpty;
    final routed = _amount(h['routedAmount']);
    return NoticeBanner(
      key: const Key('vat-correction-strip'),
      tone: under > Decimal.zero || chain
          ? StatusTone.warning
          : StatusTone.info,
      icon: Icons.fact_check_outlined,
      strip: true,
      text: parts.join(' · '),
      details: [
        if (note.isNotEmpty) note,
        [
          mode.label,
          if (mode == VatCarryMode.routed && !routed.isZero)
            signedAmount(routed),
        ].join(': '),
        if (chain)
          'Потрібні уточнюючі розрахунки за: '
              '${affected.map((p) => p.label.toLowerCase()).join(', ')}',
      ],
      actions: [
        if (chain)
          Tooltip(
            message:
                'Новий уточнюючий розрахунок за '
                '${affected.first.label.toLowerCase()}',
            child: TextButton.icon(
              key: const Key('vat-correction-create-next'),
              onPressed: () => onCreate(affected.first.toString()),
              icon: const Icon(Icons.add),
              label: const Text('Створити'),
            ),
          ),
      ],
    );
  }
}
