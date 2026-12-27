import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/sections.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../shell/target_place.dart';
import '../../sections/section_targets.dart';
import '../dashboard_data.dart';
import '../dashboard_tasks.dart';

// --- what to do ----------------------------------------------------------------

/// «Що зробити», the head of the dashboard: the most urgent task in one sentence
/// and, under it, what waits in every section, the most urgent first. A row says
/// what to do, why (the server's sentence), the amount, its state in a word and
/// one button that opens the screen where it is done. The first row has the one
/// black button of the page.
class DashboardTasksCard extends ConsumerStatefulWidget {
  const DashboardTasksCard({super.key, required this.dashKey});

  final DashboardKey dashKey;

  @override
  ConsumerState<DashboardTasksCard> createState() => _DashboardTasksCardState();
}

class _DashboardTasksCardState extends ConsumerState<DashboardTasksCard> {
  /// The height kept while the signals are counted: the sentence and a few rows.
  static const double _height = 280;

  /// The rows shown before «Показати всі».
  static const int _shown = 5;

  bool _all = false;

  @override
  void initState() {
    super.initState();
    // Reopened with the list kept for the session: it is on screen at once and
    // is counted again, so what the user has just done is no longer in it.
    final provider = dashboardTasksProvider(widget.dashKey);
    if (ref.read(provider.exists) && ref.read(provider).hasValue) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _refresh());
    }
  }

  void _refresh() {
    if (!mounted) return;
    unawaited(
      ref.read(dashboardTasksProvider(widget.dashKey).notifier).refresh(),
    );
  }

  /// Opens the screen of [task] over the dashboard; back here, the list is
  /// counted again.
  Future<void> _open(DashboardTask task) async {
    final target = task.signal.target;
    if (target == null) return;
    switch (placeOfTarget(ref, target)) {
      case TargetRoute(:final location):
        await pushPage<void>(context, location);
        _refresh();
      case TargetNowhere(:final reason):
        showErrorSnack(context, UserError(reason));
    }
  }

  @override
  Widget build(BuildContext context) {
    final provider = dashboardTasksProvider(widget.dashKey);
    final today = Fmt.date(ref.watch(businessTodayProvider));
    return TitledCard(
      key: const Key('dash-tasks'),
      title: 'Що зробити',
      icon: DsIcons.flag,
      subtitle: 'Станом на $today',
      padding: EdgeInsets.zero,
      child: CompactAsync<SectionSignals>(
        value: ref.watch(provider),
        minHeight: _height,
        padding: TitledCard.bodyPadding,
        onRetry: () => ref.invalidate(provider),
        data: _body,
      ),
    );
  }

  Widget _body(SectionSignals signals) {
    final tasks = dashboardTasks(signals);
    final visible = _all ? tasks : tasks.take(_shown).toList();
    final rest = tasks.skip(visible.length).toList();
    const line = Divider(height: DsLine.rule, thickness: DsLine.rule);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Sentence(TasksSentence.of(tasks, failed: signals.failed.length)),
        for (final (i, task) in visible.indexed) ...[
          line,
          _TaskRow(
            key: Key('dash-task-${task.signal.code}'),
            task: task,
            first: i == 0,
            onOpen: () => unawaited(_open(task)),
          ),
        ],
        if (rest.isNotEmpty) ...[
          line,
          _More(tasks: rest, onAll: () => setState(() => _all = true)),
        ],
        if (signals.failed.isNotEmpty) ...[
          line,
          _NotCounted(reasons: signals.failed, onRetry: _refresh),
        ],
      ],
    );
  }
}

/// The most urgent task as the headline of the desktop.
class _Sentence extends StatelessWidget {
  const _Sentence(this.sentence);

  final TasksSentence sentence;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      DsSpace.xl,
      DsSpace.xs,
      DsSpace.xl,
      DsSpace.xl,
    ),
    child: Row(
      children: [
        if (sentence.checked) ...[
          const CheckMark(size: DsSize.iconXl),
          const SizedBox(width: DsSpace.lg),
        ],
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                header: true,
                child: Text(
                  sentence.text,
                  key: const Key('dash-tasks-sentence'),
                  style: DsText.headline(context),
                ),
              ),
              const SizedBox(height: DsSpace.xs),
              Text(sentence.rest, style: DsText.muted(context)),
            ],
          ),
        ),
      ],
    ),
  );
}

/// One task: a line of the register in a wide window, a block with its button
/// under the text on a phone.
class _TaskRow extends StatelessWidget {
  const _TaskRow({
    super.key,
    required this.task,
    required this.first,
    required this.onOpen,
  });

  final DashboardTask task;

  /// The first row has the black button.
  final bool first;
  final VoidCallback onOpen;

  /// The columns of the register: the word of the state and the button, so they
  /// stand under one another whatever they say.
  static const double _stateWidth = 96;
  static const double _actionWidth = 196;

  /// Lines of the server's sentence before «…» (whole in its tooltip).
  static const int _textLines = 2;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final phone = DsBreakpoint.isPhone(box.maxWidth);
      final signal = task.signal;
      final title = Text(task.counted, style: DsText.strong(context));
      final text = signal.text.isEmpty
          ? null
          : Tooltip(
              message: signal.text,
              child: Text(
                signal.text,
                maxLines: phone ? null : _textLines,
                overflow: phone ? null : TextOverflow.ellipsis,
                style: DsText.muted(context),
              ),
            );
      final amount = signal.amount == null
          ? null
          : Text(
              Fmt.money(signal.amount, signal.currency),
              style: DsText.body(context).tabular,
            );
      final state = _state();
      final action = _action();
      return Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: DsSpace.xl,
          vertical: DsSpace.lg,
        ),
        child: phone
            ? Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(child: title),
                      const SizedBox(width: DsSpace.md),
                      ?state,
                    ],
                  ),
                  if (text != null) ...[
                    const SizedBox(height: DsSpace.xs),
                    text,
                  ],
                  if (amount != null) ...[
                    const SizedBox(height: DsSpace.xs),
                    amount,
                  ],
                  if (action != null) ...[
                    const SizedBox(height: DsSpace.md),
                    action,
                  ],
                ],
              )
            : Row(
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [title, ?text],
                    ),
                  ),
                  if (amount != null) ...[
                    const SizedBox(width: DsSpace.xl),
                    amount,
                  ],
                  const SizedBox(width: DsSpace.xl),
                  SizedBox(
                    width: _stateWidth,
                    child: Align(
                      alignment: AlignmentDirectional.centerEnd,
                      child: state,
                    ),
                  ),
                  const SizedBox(width: DsSpace.lg),
                  SizedBox(width: _actionWidth, child: action),
                ],
              ),
      );
    },
  );

  Widget? _state() => switch (task.state) {
    TaskState.overdue || TaskState.failed => StatusPill(
      tone: StatusTone.error,
      label: task.state.label!,
    ),
    TaskState.attention => StatusPill(
      tone: StatusTone.warning,
      label: task.state.label!,
    ),
    TaskState.plain => null,
  };

  Widget? _action() {
    final label = taskAction(task.signal.target);
    if (label == null) return null;
    final key = Key('dash-task-open-${task.signal.code}');
    return keyedAction(
      first
          ? FilledButton(key: key, onPressed: onOpen, child: Text(label))
          : OutlinedButton(key: key, onPressed: onOpen, child: Text(label)),
    );
  }
}

/// «Ще 2 справи: …» with «Показати всі»: the rows that are not shown yet, by
/// name.
class _More extends StatelessWidget {
  const _More({required this.tasks, required this.onAll});

  final List<DashboardTask> tasks;
  final VoidCallback onAll;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: DsSpace.xl,
      vertical: DsSpace.md,
    ),
    child: Row(
      children: [
        Expanded(
          child: Text(
            'Ще ${tasks.length}: '
            '${tasks.map((t) => TasksSentence.lowerFirst(t.title)).join(', ')}',
            style: DsText.muted(context),
          ),
        ),
        const SizedBox(width: DsSpace.lg),
        keyedAction(
          TextButton(
            key: const Key('dash-tasks-all'),
            onPressed: onAll,
            child: const Text('Показати всі'),
          ),
        ),
      ],
    ),
  );
}

/// The signals the server could not count: the list is not complete, and it says
/// so.
class _NotCounted extends StatelessWidget {
  const _NotCounted({required this.reasons, required this.onRetry});

  /// The code of the signal → the reason.
  final Map<String, String> reasons;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: DsSpace.xl,
      vertical: DsSpace.md,
    ),
    child: Row(
      children: [
        Expanded(
          child: Tooltip(
            message: reasons.values.toSet().join('\n'),
            child: Text(
              'Не вдалося перевірити показників: ${reasons.length}',
              key: const Key('dash-tasks-failed'),
              style: DsText.muted(context),
            ),
          ),
        ),
        const SizedBox(width: DsSpace.lg),
        keyedAction(
          TextButton(
            key: const Key('dash-tasks-retry'),
            onPressed: onRetry,
            child: const Text('Повторити'),
          ),
        ),
      ],
    ),
  );
}
