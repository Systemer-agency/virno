import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/format/period.dart';
import '../../core/session.dart';

/// Working period for an opened database that stores none and is not a demo:
/// the month of the business date, not the period left over from the previously
/// opened database.
Period currentMonthPeriod(WidgetRef ref) => Period.ofDate(
  DateTime.tryParse(ref.read(businessTodayProvider)) ??
      WorkingPeriodNotifier.now(),
);
