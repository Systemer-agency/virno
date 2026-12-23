import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/job_progress/job_progress.dart';

import '../../../harness_core/harness.dart';

/// `JobProgressView`: the progress of a long operation of the server
/// («Місяць 3 з 12», the bar) and «Скасувати».
class JobProgressViewHarness extends Harness {
  JobProgressViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<JobProgressViewHarness>(
    'хід довгої операції',
    _isProgress,
    JobProgressViewHarness.new,
  );

  static bool _isProgress(Widget w) => w is JobProgressView;

  /// «Місяць 3 з 12».
  @override
  String get text =>
      (keyed(JobProgressView.textKey).evaluate().single.widget as Text).data ??
      '';

  /// The share shown by the bar, `0..1`; `null` if unknown.
  double? get share =>
      (keyed(JobProgressView.barKey).evaluate().single.widget
              as LinearProgressIndicator)
          .value;

  /// «Скасувати».
  BusyButtonHarness get cancelButton =>
      byKey(BusyButtonHarness.kind, JobProgressView.cancelKey);

  /// Presses «Скасувати».
  Future<void> cancel() => cancelButton.tap();
}
