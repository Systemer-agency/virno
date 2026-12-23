import 'dart:async';

import 'package:flutter/foundation.dart';

import '../json.dart';
import '../models/server_enums.g.dart';
import '../rpc/rpc_client.dart';
import '../ui/error_view/error_view.dart';

/// The progress of a long server operation, as `job.get` reports its task
/// ([runJob]).
@immutable
class JobProgress {
  const JobProgress({required this.done, this.total, this.title = ''});

  /// Parses the task as returned by `job.get` (`done`, `total`, `title`).
  factory JobProgress.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return JobProgress(
      done: r.intOr('done', 0),
      total: r.optInt('total'),
      title: r.stringOr('title', ''),
    );
  }

  /// The parts done (the months of a check).
  final int done;

  /// The total number of parts; `null` if the server does not know it yet.
  final int? total;

  /// «Перевірка перепроведення 2026-03-01 — 2026-03-31».
  final String title;

  /// The part under way, counted from one, while the task runs: «місяць 3
  /// з 12» while two are done.
  int get current {
    final t = total;
    return t == null ? done + 1 : (done + 1).clamp(1, t < 1 ? 1 : t);
  }

  /// The fraction done, `0..1`; `null` if unknown.
  double? get share {
    final t = total;
    if (t == null || t <= 0) return null;
    return (done / t).clamp(0, 1).toDouble();
  }

  @override
  bool operator ==(Object other) =>
      other is JobProgress &&
      other.done == done &&
      other.total == total &&
      other.title == title;

  @override
  int get hashCode => Object.hash(done, total, title);
}

/// The task ended without its result: stopped by the server (its reason)
/// or cancelled ([cancelled]).
class JobStopped extends UserError {
  const JobStopped(super.message, {this.cancelled = false});

  /// Cancelled by `job.cancel` (the user pressed «Скасувати»).
  final bool cancelled;
}

/// The handle of a long operation a screen shows: where it is
/// ([progress]) and «Скасувати» ([cancel]). One per run of [runJob].
class JobControl {
  /// The progress of the task; `null` before it starts.
  final ValueNotifier<JobProgress?> progress = ValueNotifier(null);

  Rpc? _rpc;
  String? _id;
  bool _cancelled = false;

  /// Whether the user asked to cancel.
  bool get cancelled => _cancelled;

  /// Stops the task (`job.cancel`): [runJob] ends with a [JobStopped] marked
  /// `cancelled`. Whatever the server has already done stays; a computation
  /// keeps nothing anyway.
  Future<void> cancel() async {
    if (_cancelled) return;
    _cancelled = true;
    final rpc = _rpc;
    final id = _id;
    if (rpc != null && id != null) {
      await rpc.call('job.cancel', {'id': id});
    }
  }

  void dispose() => progress.dispose();
}

/// How often [runJob] asks `job.get`.
const jobPollEvery = Duration(milliseconds: 700);

/// Runs a long server operation (`x-kind: JOB`: started by `<name>.start`, then
/// `job.get` and `job.cancel`). Starts it with [method] and [params], reports
/// its progress on [control] until it ends and returns its result (`result` of
/// `job.get`). A stop or a cancel throws [JobStopped]. Screens start and follow
/// such operations only here.
Future<Object?> runJob(
  Rpc rpc,
  String method,
  JsonMap params, {
  JobControl? control,
  Duration pollEvery = jobPollEvery,
}) async {
  var view = asJsonMap(await rpc.call(method, params), method);
  final id = view['id'];
  if (id is! String) {
    throw FormatException('$method: відповідь без задачі');
  }
  control?._rpc = rpc;
  control?._id = id;
  // Handles a cancel that was requested before the start call returned.
  if (control != null && control._cancelled) {
    control._cancelled = false;
    await control.cancel();
  }
  while (true) {
    control?.progress.value = JobProgress.fromJson(view);
    final state = JobState.parse(view['state']);
    switch (state) {
      case JobState.done:
        return view['result'];
      case JobState.running:
        break;
      case JobState.stopped || JobState.cancelled || null:
        final reason = view['reason'];
        throw JobStopped(
          reason is String && reason.isNotEmpty
              ? reason
              : 'Операцію не завершено',
          cancelled: state == JobState.cancelled,
        );
    }
    await Future<void>.delayed(pollEvery);
    view = asJsonMap(await rpc.call('job.get', {'id': id}), 'job.get');
  }
}
