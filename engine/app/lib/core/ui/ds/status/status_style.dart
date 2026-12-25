import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';
import 'status_badge/status_badge.dart';
import 'status_pill/status_pill.dart';

/// Sizes of status marks beyond the shared tokens.
abstract final class DsStatus {
  /// Icon of a badge or a pill: fits a grid row ([DsSize.gridRow]).
  static const double icon = DsSize.iconSm;

  /// Icon size of a pill: smaller, because the pill has its own padding.
  static const double pillIcon = 14;

  /// Padding of a pill.
  static const pillPadding = EdgeInsets.symmetric(
    horizontal: DsSpace.sm,
    vertical: DsSpace.xxs,
  );

  /// The width a badge or a pill takes beside its text: the icon, the gap and
  /// the padding of the wider of the two (`ColumnRole.status`).
  static final double aroundLabel = math.max(
    icon + DsSpace.xs,
    pillPadding.horizontal + pillIcon + DsSpace.xs,
  );

  /// Diameter of a status dot (the connection indicator of the top bar).
  static const double dot = 10;
}

/// How a status looks: its tone, icon and label. Domain code maps its
/// statuses onto this (document, closing step, month, ЄРПН, submission)
/// and the screens show it with [StatusBadge] or [StatusPill].
final class StatusLook {
  const StatusLook(this.tone, this.icon, this.label);

  final StatusTone tone;
  final IconData icon;
  final String label;
}
