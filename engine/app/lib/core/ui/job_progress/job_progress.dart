import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../api/job_runner.dart';
import '../ds/ds.dart';

/// The progress of a long server operation ([runJob]) with «Скасувати»: «Місяць
/// 3 з 12» and a bar. Esc cancels while it has the focus; the button takes the
/// focus when it appears, so a keyboard user can cancel without the mouse. The
/// shared widget with which every screen shows such an operation.
class JobProgressView extends StatelessWidget {
  const JobProgressView({
    super.key,
    required this.control,
    this.unit = 'Частина',
    this.autofocus = true,
  });

  /// The run it shows.
  final JobControl control;

  /// The capitalized noun for one part: «Місяць».
  final String unit;

  /// The cancel button takes the focus when it appears.
  final bool autofocus;

  static const textKey = Key('job-progress-text');
  static const barKey = Key('job-progress-bar');
  static const cancelKey = Key('job-cancel');

  /// «Місяць 3 з 12» for [p]; «Починаємо…» before the first answer.
  static String textOf(JobProgress? p, String unit) {
    if (p == null) return 'Починаємо…';
    final total = p.total;
    return total == null ? '$unit ${p.current}' : '$unit ${p.current} з $total';
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<JobProgress?>(
    valueListenable: control.progress,
    builder: (context, p, _) => CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): control.cancel,
      },
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(textOf(p, unit), key: textKey),
                const SizedBox(height: DsSpace.xs),
                LinearProgressIndicator(key: barKey, value: p?.share),
              ],
            ),
          ),
          const SizedBox(width: DsSpace.md),
          BusyButton(
            key: cancelKey,
            busy: false,
            autofocus: autofocus,
            onPressed: control.cancel,
            icon: DsIcons.close,
            label: const Text('Скасувати'),
            kind: DsButtonKind.outlined,
          ),
        ],
      ),
    ),
  );
}
