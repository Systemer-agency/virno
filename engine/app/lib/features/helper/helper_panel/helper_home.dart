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
import '../helper_avatar/helper_avatar.dart';
import '../helper_functions.dart';
import '../helper_habits.dart';
import '../helper_history.dart';
import 'helper_leave.dart';

/// The greeting for the time of the day.
String helperGreeting(DateTime now) => switch (now.hour) {
  >= 5 && < 11 => 'Доброго ранку.',
  >= 11 && < 18 => 'Добрий день.',
  _ => 'Добрий вечір.',
};

/// The window before the first question: the helper says hello and how the day
/// stands, then what waits to be done, and at the bottom, by the field, what it
/// can do here.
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

  static const _columns = 2;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final period = ref.watch(workingPeriodProvider);
    final org = ref.watch(activeOrganizationProvider).value?.id;
    final object = screen.object;
    // The dashboard shows them all itself.
    final day =
        org != null &&
            object == null &&
            screen.location.path != AppRoutes.dashboard
        ? (org: org, period: period)
        : null;
    final functions = helperFunctions(screen, data: data, period: period);
    // The person has not talked to the helper on this device.
    final first = ref.watch(helperHistoryProvider.select((t) => t.isEmpty));
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Hello(day: day, about: object?.title),
        if (day != null) _Tasks(day: day),
        const Spacer(),
        const SizedBox(height: DsSpace.lg),
        for (var i = 0; i < functions.length; i += _columns)
          Padding(
            padding: const EdgeInsets.only(bottom: DsSpace.md),
            child: IntrinsicHeight(
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (var j = i; j < i + _columns; j++) ...[
                    if (j > i) const SizedBox(width: DsSpace.md),
                    Expanded(
                      child: j < functions.length
                          ? _Function(functions[j], onRun: onRun)
                          : const SizedBox.shrink(),
                    ),
                  ],
                ],
              ),
            ),
          ),
        if (first) const _HowTo(),
      ],
    );
  }
}

/// The face, the greeting for the time of the day and a line on how it stands.
class _Hello extends ConsumerWidget {
  const _Hello({required this.day, required this.about});

  final DashboardKey? day;

  /// The object on the screen the questions are about.
  final String? about;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final signals = switch (day) {
      final day? => ref.watch(dashboardTasksProvider(day)).value,
      null => null,
    };
    final about = this.about;
    final stands = about != null
        ? 'Перед вами: $about. Що з ним зробити?'
        : signals == null
        ? 'Чим допомогти?'
        : '${TasksSentence.of(dashboardTasks(signals), failed: signals.failed.length).text} '
              'Чим допомогти?';
    return Row(
      children: [
        const HelperAvatar(size: HelperAvatar.large, greets: true),
        const SizedBox(width: DsSpace.lg),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                helperGreeting(ref.watch(helperClockProvider)()),
                key: const Key('helper-greeting'),
                style: DsText.title(context),
              ),
              const SizedBox(height: DsSpace.xs),
              Text(stands),
            ],
          ),
        ),
      ],
    );
  }
}

/// A ready function: a cell of the grid.
class _Function extends StatelessWidget {
  const _Function(this.function, {required this.onRun});

  final HelperFunction function;
  final ValueChanged<HelperFunction> onRun;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    final cell = keyedAction(
      Material(
        key: Key('helper-function-${function.id}'),
        color: shape.outlined ? scheme.surface : scheme.secondaryContainer,
        clipBehavior: Clip.antiAlias,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(shape.radiusControl),
          side: shape.tileSide(scheme),
        ),
        child: InkWell(
          onTap: () => onRun(function),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: DsSize.touchTarget),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: DsSpace.md,
                vertical: DsSpace.xs,
              ),
              child: Row(
                children: [
                  Icon(function.icon, size: DsSize.iconMd),
                  const SizedBox(width: DsSpace.md),
                  Expanded(child: Text(function.label)),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    return switch (function.hint) {
      final hint? => Tooltip(message: hint, child: cell),
      null => cell,
    };
  }
}

/// How to talk to the helper, until the first conversation.
class _HowTo extends StatelessWidget {
  const _HowTo();

  @override
  Widget build(BuildContext context) => DecoratedBox(
    key: const Key('helper-how'),
    decoration: BoxDecoration(
      color: Theme.of(context).colorScheme.surfaceContainerLow,
      borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
    ),
    child: Padding(
      padding: const EdgeInsets.all(DsSpace.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('Пишіть, як колезі', style: DsText.strong(context)),
          const SizedBox(height: DsSpace.xs),
          Text(
            '«Скільки нам винен ТОВ «Приклад»?», «Чому не проводиться?». '
            'Відкритий документ я бачу сам. Можна додати фото рахунку чи PDF.',
            style: DsText.muted(context),
          ),
        ],
      ),
    ),
  );
}

/// The most urgent tasks of the dashboard, each opens the place where it is
/// done.
class _Tasks extends ConsumerStatefulWidget {
  const _Tasks({required this.day});

  final DashboardKey day;

  @override
  ConsumerState<_Tasks> createState() => _TasksState();
}

class _TasksState extends ConsumerState<_Tasks> {
  static const _shown = 3;

  @override
  void initState() {
    super.initState();
    // Counted before: the person may have done some of them since.
    final provider = dashboardTasksProvider(widget.day);
    if (ref.read(provider.exists) && ref.read(provider).hasValue) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) unawaited(ref.read(provider.notifier).refresh());
      });
    }
  }

  Future<void> _open(DashboardTask task) async {
    switch (placeOfTarget(ref, task.signal.target!)) {
      case TargetRoute(:final location):
        leaveHelper(context);
        await pushPage<void>(context, location);
      case TargetNowhere(:final reason):
        showErrorSnack(context, UserError(reason));
    }
  }

  @override
  Widget build(BuildContext context) {
    // It is the dashboard that says why they are not counted.
    final signals = ref.watch(dashboardTasksProvider(widget.day)).value;
    final tasks = signals == null
        ? const <DashboardTask>[]
        : dashboardTasks(signals);
    if (tasks.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(top: DsSpace.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // Not a `SectionTitle`: it measures its room, and this column is
          // asked for its own height.
          Semantics(
            header: true,
            child: Text(
              tasks.length <= _shown
                  ? 'Що зробити'
                  : 'Що зробити: найперше з ${tasks.length}',
              style: SectionTitle.styleOf(context, minor: true),
            ),
          ),
          for (final task in tasks.take(_shown))
            Padding(
              padding: const EdgeInsets.only(top: DsSpace.xs),
              child: _Task(
                task,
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

class _Task extends StatelessWidget {
  const _Task(this.task, {this.onTap});

  final DashboardTask task;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final style = DsText.body(context)
        .copyWith(color: scheme.onPrimaryContainer);
    return keyedAction(
      Material(
        key: Key('helper-task-${task.signal.code}'),
        color: DsSectionScope.tintOf(context),
        clipBehavior: Clip.antiAlias,
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
        child: InkWell(
          onTap: onTap,
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: DsSize.control),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: DsSpace.lg,
                vertical: DsSpace.xs,
              ),
              child: Row(
                children: [
                  Expanded(child: Text(task.counted, style: style)),
                  if (task.state.label case final state?) ...[
                    const SizedBox(width: DsSpace.md),
                    Text(
                      state,
                      style: DsText.caption(context)
                          .copyWith(color: scheme.onPrimaryContainer),
                    ),
                  ],
                  if (onTap != null) ...[
                    const SizedBox(width: DsSpace.xs),
                    Icon(
                      DsIcons.chevronRight,
                      size: DsSize.iconMd,
                      color: scheme.onPrimaryContainer,
                    ),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
