import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/session.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../shell/routes.dart';
import '../../../shell/screen_context.dart';
import '../../../shell/target_place.dart';
import '../../dashboard/dashboard_data.dart';
import '../../dashboard/dashboard_tasks.dart';
import '../../sections/section_targets.dart';
import '../helper_functions.dart';

/// The greeting for the time of the day.
String helperGreeting(DateTime now) => switch (now.hour) {
  >= 5 && < 11 => 'Доброго ранку.',
  >= 11 && < 18 => 'Добрий день.',
  _ => 'Добрий вечір.',
};

/// The panel before the first question: what waits to be done, when nothing is
/// open that the questions would be about, and what the helper can do here.
class HelperHome extends ConsumerWidget {
  const HelperHome({
    super.key,
    required this.screen,
    required this.data,
    required this.onRun,
  });

  final ScreenContext screen;

  /// The helper may read the base.
  final bool data;
  final ValueChanged<HelperFunction> onRun;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final period = ref.watch(workingPeriodProvider);
    final org = ref.watch(activeOrganizationProvider).value?.id;
    // The dashboard shows them all itself.
    final tasks =
        org != null &&
        screen.object == null &&
        screen.location.path != AppRoutes.dashboard;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (tasks) _Tasks(dashKey: (org: org, period: period)),
        const SectionTitle.minor('Що я можу зробити'),
        const SizedBox(height: DsSpace.xs),
        for (final f in helperFunctions(screen, data: data, period: period))
          keyedAction(
            ListTile(
              key: Key('helper-function-${f.id}'),
              contentPadding: EdgeInsets.zero,
              leading: Icon(f.icon),
              title: Text(f.label),
              subtitle: switch (f.hint) {
                final hint? => Text(hint, style: DsText.captionMuted(context)),
                null => null,
              },
              onTap: () => onRun(f),
            ),
          ),
      ],
    );
  }
}

/// The most urgent tasks of the dashboard, each with the button that opens the
/// place where it is done.
class _Tasks extends ConsumerStatefulWidget {
  const _Tasks({required this.dashKey});

  final DashboardKey dashKey;

  @override
  ConsumerState<_Tasks> createState() => _TasksState();
}

class _TasksState extends ConsumerState<_Tasks> {
  static const _shown = 3;

  @override
  void initState() {
    super.initState();
    // Counted before: the person may have done some of them since.
    final provider = dashboardTasksProvider(widget.dashKey);
    if (ref.read(provider.exists) && ref.read(provider).hasValue) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) unawaited(ref.read(provider.notifier).refresh());
      });
    }
  }

  Future<void> _open(DashboardTask task) async {
    switch (placeOfTarget(ref, task.signal.target!)) {
      case TargetRoute(:final location):
        await pushPage<void>(context, location);
      case TargetNowhere(:final reason):
        showErrorSnack(context, UserError(reason));
    }
  }

  @override
  Widget build(BuildContext context) {
    final counted = ref.watch(dashboardTasksProvider(widget.dashKey));
    final signals = counted.value;
    // It is the dashboard that says why they are not counted.
    if (signals == null && counted.hasError) return const SizedBox.shrink();
    final tasks = signals == null ? null : dashboardTasks(signals);
    return Padding(
      padding: const EdgeInsets.only(bottom: DsSpace.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SectionTitle.minor(
            tasks == null || tasks.length <= _shown
                ? 'Що зробити'
                : 'Що зробити: найперше з ${tasks.length}',
          ),
          if (tasks == null)
            Text('Рахую справи…', style: DsText.muted(context))
          else if (tasks.isEmpty)
            Text(
              TasksSentence.of(tasks, failed: signals!.failed.length).text,
              style: DsText.muted(context),
            )
          else
            for (final task in tasks.take(_shown))
              keyedAction(
                ListTile(
                  key: Key('helper-task-${task.signal.code}'),
                  contentPadding: EdgeInsets.zero,
                  title: Text(task.counted),
                  subtitle: switch (task.state.label) {
                    final state? => Text(
                      state,
                      style: DsText.captionMuted(context),
                    ),
                    null => null,
                  },
                  trailing: taskAction(task.signal.target) == null
                      ? null
                      : const Icon(DsIcons.chevronRight),
                  onTap: taskAction(task.signal.target) == null
                      ? null
                      : () => unawaited(_open(task)),
                ),
              ),
        ],
      ),
    );
  }
}
