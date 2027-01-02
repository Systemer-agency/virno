import 'dart:async';

import 'package:flutter/foundation.dart' show immutable;
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/sections.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/models/target.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/session_epoch.dart';
import 'dashboard_data.dart';

/// How urgent a row of «Що зробити» is, in a word: the word stands beside the
/// row, so the colour never carries the meaning alone.
enum TaskState {
  /// Its term has passed.
  overdue('Прострочено'),

  /// It fails without a term (a closing that stopped on an error).
  failed('Помилка'),

  /// Its term is near, or it holds up other work.
  attention('Увага'),

  /// The ordinary work of the area: no word.
  plain(null);

  const TaskState(this.label);

  final String? label;
}

/// A row of «Що зробити»: a signal with something waiting, from whichever
/// section it comes.
@immutable
class DashboardTask {
  const DashboardTask(this.signal);

  final SignalValue signal;

  /// What to do, with a verb first; the name of the signal from a server that
  /// does not say it.
  String get title => signal.task ?? signal.label ?? signal.code;

  /// [title] with the number of what waits («Закрити місяці (11)»).
  String get counted => signal.count > 1 ? '$title (${signal.count})' : title;

  TaskState get state => switch (signal.severity) {
    DiagnosticSeverity.error when (signal.overdue ?? 0) > 0 =>
      TaskState.overdue,
    DiagnosticSeverity.error => TaskState.failed,
    DiagnosticSeverity.warning => TaskState.attention,
    DiagnosticSeverity.info => TaskState.plain,
  };
}

/// The rows of «Що зробити», the most urgent first: what is overdue or fails,
/// then what needs attention, then ordinary work; among equals the oldest date
/// first, and those without a date in the order of the menu.
List<DashboardTask> dashboardTasks(SectionSignals signals) {
  final rows = [
    for (final v in signals.values.values)
      if (v.count > 0) DashboardTask(v),
  ].indexed.toList();
  int urgency(DashboardTask t) => switch (t.signal.severity) {
    DiagnosticSeverity.error => 0,
    DiagnosticSeverity.warning => 1,
    DiagnosticSeverity.info => 2,
  };
  rows.sort((a, b) {
    final (ai, at) = a;
    final (bi, bt) = b;
    final byUrgency = urgency(at).compareTo(urgency(bt));
    if (byUrgency != 0) return byUrgency;
    final byDate = switch ((at.signal.date, bt.signal.date)) {
      (final x?, final y?) => x.compareTo(y),
      (_?, null) => -1,
      (null, _?) => 1,
      (null, null) => 0,
    };
    return byDate != 0 ? byDate : ai.compareTo(bi);
  });
  return [for (final (_, t) in rows) t];
}

/// The first line of the desktop: the most urgent task, or that nothing waits.
/// It calls the books checked only when every signal has been counted.
@immutable
class TasksSentence {
  const TasksSentence._(
    this.text, {
    this.rest,
    this.count,
    this.checked = false,
  });

  factory TasksSentence.of(List<DashboardTask> tasks, {required int failed}) {
    if (tasks.isEmpty) {
      return failed > 0
          ? const TasksSentence._(
              'Не все вдалося перевірити.',
              rest: 'Серед перевіреного нагальних справ немає',
            )
          : const TasksSentence._(
              'Нагальних справ немає.',
              rest: 'Перевірено все, до чого у вас є доступ',
              checked: true,
            );
    }
    final overdue = tasks.where((t) => t.state == TaskState.overdue).length;
    return TasksSentence._(
      'Найперше: ${lowerFirst(tasks.first.title)}.',
      count: [
        'Усього справ: ${tasks.length}',
        if (overdue > 0) 'прострочено: $overdue',
      ].join(', '),
    );
  }

  final String text;

  /// The line under it, when no task waits.
  final String? rest;

  /// How many tasks wait, and how many of them are late.
  final String? count;

  /// Everything was checked and nothing waits: the check mark may stand here.
  final bool checked;

  /// [text] with a small first letter, as inside a sentence; an abbreviation
  /// («ПДВ») keeps its capitals.
  static String lowerFirst(String text) {
    if (text.length < 2) return text.toLowerCase();
    final second = text[1];
    final abbreviation = second != second.toLowerCase();
    return abbreviation ? text : text[0].toLowerCase() + text.substring(1);
  }
}

/// What the button of a row does, by the screen its signal leads to; `null` if
/// the row leads nowhere in this client.
String? taskAction(Target? target) => switch (target?.kind) {
  null || TargetKind.dashboard => null,
  TargetKind.documentJournal => 'Показати документи',
  TargetKind.document => 'Відкрити документ',
  TargetKind.newDocument => 'Створити документ',
  TargetKind.catalog ||
  TargetKind.catalogItem ||
  TargetKind.newCatalogItem => 'Відкрити довідник',
  TargetKind.report => 'Показати звіт',
  TargetKind.section => 'Відкрити розділ',
  TargetKind.processor => 'Відкрити обробку',
  TargetKind.regform => 'Відкрити звітність',
  TargetKind.closing => 'Відкрити закриття',
  TargetKind.chartOfAccounts => 'Відкрити план рахунків',
  TargetKind.settings => 'Відкрити налаштування',
  TargetKind.helpPage => 'Відкрити довідку',
  TargetKind.auditJournal => 'Показати журнал',
};

/// The method that counts the signals.
const tasksMethod = 'review.signal.list';

/// The signals of every section for the organization and the working period, in
/// one `review.signal.list` without a section. All of them are counted when the
/// desktop opens, when the user comes back to it and by «Оновити»; a change
/// made meanwhile counts the light ones again ([followChanges]). Kept for the
/// session, so the desktop shows the last list at once.
final dashboardTasksProvider = AsyncNotifierProvider.autoDispose
    .family<DashboardTasksNotifier, SectionSignals, DashboardKey>(
      DashboardTasksNotifier.new,
    );

class DashboardTasksNotifier extends AsyncNotifier<SectionSignals> {
  DashboardTasksNotifier(this.key);

  /// The window after a change, in which the changes are counted together.
  static const followDelay = Duration(seconds: 1);

  final DashboardKey key;

  @override
  Future<SectionSignals> build() {
    keepForSession(ref);
    // The server counts only what the user may see.
    reloadOnChanges(ref, (_) => false);
    followChanges(
      ref,
      (c) => c.mayChangeBooks,
      () => unawaited(_follow(lightOnly: true)),
      delay: followDelay,
    );
    return _fetch();
  }

  /// Counts everything again: the user is back on the desktop.
  Future<void> refresh() => _follow();

  Future<void> _follow({bool lightOnly = false}) async {
    if (!ref.mounted) return;
    try {
      final next = await _fetch(lightOnly: lightOnly);
      if (!ref.mounted) return;
      final before = state.value;
      state = AsyncData(
        lightOnly && before != null ? before.merge(next) : next,
      );
    } on Object catch (e, st) {
      // The list shown may be out of date, so the card says why and offers
      // «Повторити».
      if (ref.mounted) state = AsyncError<SectionSignals>(e, st);
    }
  }

  Future<SectionSignals> _fetch({bool lightOnly = false}) async {
    final answer = await ref.read(rpcProvider).call(tasksMethod, {
      'org': key.org,
      'period': key.period.toString(),
      if (lightOnly) 'cost': SignalCostAsked.light.wire,
    });
    return SectionSignals.fromJson(asJsonMap(answer, tasksMethod));
  }
}
