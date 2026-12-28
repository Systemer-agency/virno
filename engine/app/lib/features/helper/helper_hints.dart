import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/session.dart';
import '../../shell/routes.dart';
import '../../shell/screen_context.dart';
import '../dashboard/dashboard_tasks.dart';
import 'helper_api.dart';
import 'helper_chat.dart';
import 'helper_consent.dart';
import 'helper_functions.dart';
import 'helper_habits.dart';

/// What the helper says first, over its button on the page. It is composed here,
/// from what the program already knows: no language model takes part, nothing is
/// sent anywhere and nothing is paid for.
@immutable
sealed class HelperHint {
  const HelperHint();

  /// What it is about, for the habits of the person ([HelperHabits.shown],
  /// [HelperHabits.muted]).
  String get key;

  String get text;

  /// The line under the [text].
  String? get detail => null;

  /// The button.
  String get action;
}

/// An answer has come while the panel was closed.
final class NewsHint extends HelperHint {
  const NewsHint(this.entry);

  final ChatEntry entry;

  @override
  String get key => 'news';

  @override
  String get text => switch (entry) {
    ChatAnswer(:final drafts) when drafts.isNotEmpty =>
      'Заповнений документ готовий',
    ChatFailure() => 'Відповісти не вдалося',
    ChatAnswer() || ChatQuestion() => 'Відповідь готова',
  };

  @override
  String get action => 'Показати';
}

/// What the helper can do here; said once and never again.
final class TipHint extends HelperHint {
  const TipHint({
    required this.key,
    required this.text,
    required this.detail,
    required this.action,
    this.function,
  });

  @override
  final String key;
  @override
  final String text;
  @override
  final String detail;
  @override
  final String action;

  /// What the button does; without it, it opens the panel.
  final HelperFunction? function;
}

/// The most urgent thing to do, from «Що зробити» of the dashboard.
final class TaskHint extends HelperHint {
  const TaskHint(this.task);

  final DashboardTask task;

  @override
  String get key => 'task.${task.signal.code}';

  @override
  String get text => switch (task.state.label) {
    final state? => '$state: ${TasksSentence.lowerFirst(task.counted)}',
    null => task.counted,
  };

  @override
  String? get detail => switch (task.signal.text.trim()) {
    '' => null,
    final text => text,
  };

  @override
  String get action => taskAction(task.signal.target) ?? 'Відкрити';
}

/// The first meeting.
const helloTip = TipHint(
  key: HelperHabits.hello,
  text: 'Я помічник. Запитуйте, коли щось незрозуміло',
  detail:
      'Підкажу, як зробити потрібне в програмі, і прочитаю фото рахунку. '
      'Сховати мене або перетягнути вище можна будь-коли.',
  action: 'Познайомитися',
);

/// A document may be filled in from a description.
const fillTip = TipHint(
  key: 'tip.fill',
  text: 'Опишіть операцію словами, і я заповню документ',
  detail: 'Ви перевірите його й запишете самі.',
  action: 'Описати',
  function: fillFunction,
);

/// A report may be explained.
const reportTip = TipHint(
  key: 'tip.report',
  text: 'Можу сказати словами, що показує цей звіт',
  detail: 'Головне, що змінилося й що варте уваги.',
  action: 'Зробити висновок',
  function: conclusionFunction,
);

/// What to say first.
final helperHintsProvider = Provider<HelperHints>(HelperHints.new);

class HelperHints {
  HelperHints(this._ref);

  final Ref _ref;

  /// The tip for the page that is open, if it has not been given yet.
  TipHint? tip() {
    final habits = _ref.read(helperHabitsProvider);
    if (habits.level != HelperLevel.all) return null;
    if (!habits.muted.contains(helloTip.key)) return helloTip;
    // The rest is done by the model, with the data of the base.
    if (_ref.read(helperServiceProvider) == null) return null;
    final consent = _ref.read(helperConsentProvider);
    if (consent.talks && !consent.readsData) return null;
    final object = _ref.read(screenContextProvider).read().object;
    final tip = switch (object?.kind) {
      ScreenObjectKind.document when !object!.posted && !object.deletionMark =>
        fillTip,
      ScreenObjectKind.report => reportTip,
      _ => null,
    };
    return tip == null || habits.muted.contains(tip.key) ? null : tip;
  }

  /// The most urgent task that was not spoken of today; `null` on the
  /// dashboard, which shows them all, and when they cannot be counted.
  Future<TaskHint?> task() async {
    if (_onDashboard) return null;
    final org = _ref.read(activeOrganizationProvider).value?.id;
    if (org == null) return null;
    final provider = dashboardTasksProvider((
      org: org,
      period: _ref.read(workingPeriodProvider),
    ));
    try {
      // Counted when the dashboard was open: the person may have done it since.
      if (_ref.read(provider.exists) && _ref.read(provider).hasValue) {
        await _ref.read(provider.notifier).refresh();
      }
      final signals = await _ref.read(provider.future);
      if (_onDashboard) return null;
      final habits = _ref.read(helperHabitsProvider);
      final today = _ref.read(businessTodayProvider);
      for (final task in dashboardTasks(signals)) {
        final hint = TaskHint(task);
        if (_matters(task.state, habits.level) &&
            taskAction(task.signal.target) != null &&
            habits.allows(hint.key, today)) {
          return hint;
        }
      }
    } on Object {
      // It was not asked for: the dashboard says why when it is opened.
    }
    return null;
  }

  static bool _matters(TaskState state, HelperLevel level) => switch (state) {
    TaskState.overdue || TaskState.failed => level != HelperLevel.none,
    TaskState.attention => level == HelperLevel.all,
    TaskState.plain => false,
  };

  /// The most things it says first in a day, and the hours of the evening and
  /// the night when it says none.
  static const mostInDay = 3;
  static const _quietFrom = 21;
  static const _quietTo = 8;

  /// Whether it may say something first now.
  bool get maySpeak {
    final habits = _ref.read(helperHabitsProvider);
    final hour = _ref.read(helperClockProvider)().hour;
    return habits.level != HelperLevel.none &&
        hour >= _quietTo &&
        hour < _quietFrom &&
        habits.saidThatDay(_ref.read(businessTodayProvider)) < mostInDay;
  }

  bool get _onDashboard =>
      _ref.read(screenContextProvider).read().location.path ==
      AppRoutes.dashboard;

  /// [hint] is on the screen: a tip never comes again, a task not today.
  void said(HelperHint hint) {
    final habits = _ref.read(helperHabitsProvider.notifier);
    final today = _ref.read(businessTodayProvider);
    switch (hint) {
      case TipHint():
        habits
          ..mute(hint.key)
          ..speaks(today);
      case TaskHint():
        habits
          ..show(hint.key, today)
          ..speaks(today);
      case NewsHint():
    }
  }

  /// The person put [hint] off.
  void later(HelperHint hint) {
    if (hint is! TaskHint) return;
    _ref
        .read(helperHabitsProvider.notifier)
        .putOff(hint.key, _ref.read(helperClockProvider)());
  }
}
