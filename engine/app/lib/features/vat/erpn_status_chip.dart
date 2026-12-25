import 'package:material_ui/material_ui.dart';

import '../../core/ui/ds/ds.dart';
import '../../core/models/server_enums.g.dart';
import 'vat_models.dart';

/// The tone of an ЄРПН status; `null` means a status from a newer server.
StatusTone erpnStatusTone(VatErpnStatus? status) => switch (status) {
  VatErpnStatus.registered => StatusTone.success,
  VatErpnStatus.suspended => StatusTone.warning,
  VatErpnStatus.rejected => StatusTone.error,
  VatErpnStatus.awaitingBuyer => StatusTone.pending,
  VatErpnStatus.notSubmitted || null => StatusTone.neutral,
};

/// The icon of an ЄРПН status; `null` means a status from a newer server.
IconData erpnStatusIcon(VatErpnStatus? status) => switch (status) {
  VatErpnStatus.registered => DsIcons.stamp,
  VatErpnStatus.suspended => DsIcons.pause,
  VatErpnStatus.rejected => DsIcons.block,
  VatErpnStatus.awaitingBuyer => DsIcons.hourglass,
  VatErpnStatus.notSubmitted || null => DsIcons.outbox,
};

/// Dense status pill for tables (fits a 28 px row).
class ErpnStatusChip extends StatelessWidget {
  const ErpnStatusChip({
    super.key,
    required this.status,
    this.rawStatus = '',
    this.tooltip,
  });

  /// `null` for a status from a newer server, shown as [rawStatus].
  final VatErpnStatus? status;

  /// Wire value, shown when the status is unknown to this client.
  final String rawStatus;
  final String? tooltip;

  @override
  Widget build(BuildContext context) => StatusPill(
    tone: erpnStatusTone(status),
    icon: erpnStatusIcon(status),
    label: status.labelOr(rawStatus),
    tooltip: tooltip,
  );
}
