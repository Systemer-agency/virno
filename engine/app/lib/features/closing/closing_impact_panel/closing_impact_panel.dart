import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/period.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../closing_api.dart';
import '../closing_impact.dart';
import '../closing_impact_view/closing_impact_view.dart';

/// «Що зміниться після перезакриття» for [period] of [org]. The trial
/// re-closing runs on the server when the accountant presses «Порахувати» (on a
/// full database it takes up to a minute and holds the database, so neither the
/// tab nor the re-closing dialog starts it by itself). While it runs, a
/// progress bar shows the month and closing step it is at ([ImpactProgress]);
/// then comes the report ([ClosingImpactView]), the same on the tab and in the
/// dialog ([closingImpactProvider]).
///
/// [inDialog] means inside the re-closing dialog: the button does not take
/// focus from «Перезакрити місяць», and the report has no repost check.
///
/// When «Порахувати» is pressed from the keyboard, its focus passes to the
/// report when it arrives (one Tab stop, ↑ ↓ scroll it): the button disappears,
/// and focus must not fall on whatever comes next, which in the dialog is the
/// lock date checkbox that Enter would toggle.
class ClosingImpactPanel extends ConsumerStatefulWidget {
  const ClosingImpactPanel({
    super.key,
    required this.org,
    required this.period,
    this.autofocus = false,
    this.inDialog = false,
  });

  final String org;
  final Period period;
  final bool autofocus;
  final bool inDialog;

  @override
  ConsumerState<ClosingImpactPanel> createState() => _ClosingImpactPanelState();
}

class _ClosingImpactPanelState extends ConsumerState<ClosingImpactPanel> {
  final _run = FocusNode(debugLabel: 'closing-impact-run');

  /// «Порахувати» had focus when pressed, so the report takes it.
  bool _focusReport = false;

  @override
  void dispose() {
    _run.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final org = widget.org;
    final period = widget.period;
    final inDialog = widget.inDialog;
    final autofocus = widget.autofocus;
    final key = (org: org, from: period);
    final run = ref.watch(closingImpactProvider(key));
    if (run.report case final report?) {
      return switch (report.month(period)) {
        final m? => ClosingImpactView(
          key: ValueKey('impact-$period'),
          impact: m,
          later: report.laterChanged(period),
          autofocus: autofocus,
          takeFocus: _focusReport,
          onRepostCheck: inDialog
              ? null
              : (control) => ref
                    .read(closingApiProvider)
                    .repostCheck(org, period, control: control),
        ),
        null => Center(
          child: Text(
            '${period.label}: звіт впливу будується для закритих місяців',
            key: const Key('closing-impact-none'),
          ),
        ),
      };
    }
    final progress = run.progress;
    final body = Column(
      key: const Key('closing-impact-start'),
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          'Пробне перезакриття покаже, що зміниться: проводки кроків '
          'закриття, ОСВ і декларацію з ПДВ — до і після. Нічого не '
          'зберігається. ${inDialog ? 'Перезакрити можна, не чекаючи.' : 'На великій базі розрахунок триває до хвилини.'}',
        ),
        const SizedBox(height: DsSpace.md),
        BusyButton(
          key: const Key('closing-impact-run'),
          busy: run.running,
          autofocus: autofocus && !inDialog,
          focusNode: _run,
          onPressed: () {
            _focusReport = _run.hasFocus;
            ref.read(closingImpactProvider(key).notifier).run();
          },
          icon: Icons.calculate_outlined,
          label: const Text('Порахувати'),
          kind: inDialog ? DsButtonKind.outlined : DsButtonKind.filled,
        ),
        if (run.running) ...[
          const SizedBox(height: DsSpace.md),
          LinearProgressIndicator(
            key: const Key('closing-impact-progress-bar'),
            value: progress?.fraction,
            semanticsLabel: 'Пробне перезакриття',
          ),
          const SizedBox(height: DsSpace.xs),
          withSemanticsId(
            'status:closing-impact-progress',
            Text(
              progress?.text ?? 'Готую пробне перезакриття…',
              key: const Key('closing-impact-progress'),
            ),
          ),
        ],
        if (run.error case final e?) ...[
          const SizedBox(height: DsSpace.md),
          NoticeBanner(
            key: const Key('closing-impact-error'),
            tone: StatusTone.error,
            text:
                'Не вдалося розрахувати, що зміниться після перезакриття: '
                '${describeError(e)}',
          ),
        ],
      ],
    );
    return inDialog
        ? Padding(padding: const EdgeInsets.all(DsSpace.md), child: body)
        : Align(
            alignment: Alignment.topLeft,
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(DsSpace.lg),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 720),
                child: body,
              ),
            ),
          );
  }
}
