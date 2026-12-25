import 'package:material_ui/material_ui.dart';

import '../../../core/format/decimal.dart';
import '../../../core/format/formatters.dart';
import '../../../core/ui/ds/ds.dart';
import '../erpn_status_chip.dart';
import '../vat_models.dart';

/// The text for the days to a registration deadline: `залишилось 3 дн.`,
/// `сьогодні останній день`; past it, `строк минув 5 дн. тому`, never
/// `залишилось -5 дн.`. It does not say «прострочено на … дн.» with a fine,
/// because a decreasing adjustment carries no penalty for the supplier.
String _daysLeftText(int days, {required bool buyer}) {
  if (days > 0) return 'залишилось $days дн.';
  if (days == 0) return 'сьогодні останній день';
  return '${buyer ? 'строк покупця' : 'строк'} минув ${-days} дн. тому';
}

/// Registration state of a tax invoice / adjustment in ЄРПН (`extra.erpn`).
class ErpnStrip extends StatelessWidget {
  const ErpnStrip({super.key, required this.info, required this.onReceipts});

  final ErpnInfo info;

  /// Opens the ЄРПН receipts (квитанції) of the document.
  final VoidCallback onReceipts;

  @override
  Widget build(BuildContext context) {
    final late = info.daysLate > 0;
    final penalty = Decimal.tryParse(info.penalty ?? '');
    final parts = <String>[
      'ЄРПН: ${info.statusLabel}',
      if (info.regNumber case final n? when n.isNotEmpty)
        'реєстраційний № $n'
            '${info.registeredAt == null ? '' : ' від ${Fmt.date(info.registeredAt)}'}',
      if (!info.isRegistered && info.buyerRegisters && info.isNotSubmitted)
        // п. 89 підрозд. 2 розд. XX ПКУ: the days run from the receipt by
        // the buyer
        'реєструє покупець після отримання РК'
            '${info.deadline == null ? '' : ': якщо надіслати сьогодні — '
                      'до ${Fmt.date(info.deadline)}'}'
      else if (!info.isRegistered && info.deadline != null)
        info.buyerRegisters
            ? 'реєструє покупець до ${Fmt.date(info.deadline)}'
            : 'граничний строк реєстрації ${Fmt.date(info.deadline)}',
      if (!info.isRegistered &&
          !late &&
          info.daysLeft != null &&
          !(info.buyerRegisters && info.isNotSubmitted))
        _daysLeftText(info.daysLeft!, buyer: info.buyerRegisters),
      if (late) 'прострочено на ${info.daysLate} дн.',
      if (penalty != null && !penalty.isZero)
        'штраф ${Fmt.amount(info.penalty)} грн'
            '${info.penaltyByScale == null ? '' : ' (за шкалою від суми ПДВ — '
                      '${Fmt.amount(info.penaltyByScale)} грн)'}',
    ];
    final reason = info.reason;
    return NoticeBanner(
      key: const Key('erpn-strip'),
      // Past the deadline there is a penalty. A document not sent yet still has
      // to be registered (п. 201.10 ПКУ). Otherwise the tone follows the
      // status.
      tone: late
          ? StatusTone.error
          : switch (erpnStatusTone(info.status)) {
              StatusTone.neutral => StatusTone.warning,
              final tone => tone,
            },
      icon: info.isRegistered ? Icons.verified_outlined : Icons.schedule,
      strip: true,
      text: [
        parts.join(' · '),
        if (reason != null && reason.isNotEmpty && !info.isRegistered) reason,
      ].join('. '),
      actions: [
        TextButton.icon(
          key: const Key('erpn-receipts'),
          onPressed: onReceipts,
          icon: const Icon(Icons.receipt_outlined),
          label: const Text('Квитанції'),
        ),
      ],
    );
  }
}
