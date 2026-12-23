import 'package:oblik/core/json.dart';

import 'fake_rpc.dart';

/// A long operation of the fake server (`x-kind: JOB`): its start [method]
/// returns the task, each `job.get` advances it by one part and `job.cancel`
/// cancels it, as the server queue does.
class FakeJob {
  FakeJob(
    this.rpc,
    this.method, {
    required this.total,
    required this.result,
    this.title = 'Довга операція',
    this.stopAt,
    this.stopReason = 'Зупинено: умова кроку змінилася',
  }) {
    rpc.on(method, (params) {
      started = params;
      return view();
    });
    rpc.on('job.get', (params) {
      if (state == 'RUNNING') {
        done += 1;
        if (stopAt != null && done >= stopAt!) {
          state = 'STOPPED';
        } else if (done >= total) {
          state = 'DONE';
        }
      }
      return view();
    });
    rpc.on('job.cancel', (params) {
      state = 'CANCELLED';
      return view();
    });
  }

  final FakeRpc rpc;
  final String method;
  final int total;
  final Object? result;
  final String title;

  /// The part after which the server stops the task.
  final int? stopAt;
  final String stopReason;

  static const id = '00000000-0000-4000-8000-000000000001';

  JsonMap? started;
  int done = 0;
  String state = 'RUNNING';

  /// The task as `job.get` answers it.
  JsonMap view() => {
    'id': id,
    'method': method,
    'title': title,
    'state': state,
    'stateLabel': state,
    'done': done,
    'total': total,
    if (state == 'STOPPED') 'reason': stopReason,
    if (state == 'CANCELLED') 'reason': 'Скасовано: Тестовий бухгалтер',
    if (state == 'DONE') 'result': result,
  };
}

/// The task of a long operation [method] that the fake server finished
/// immediately with [result]: what its start returns when a test does not
/// follow its parts.
JsonMap doneJob(String method, Object? result) => {
  'id': FakeJob.id,
  'method': method,
  'title': 'Довга операція',
  'state': 'DONE',
  'stateLabel': 'Завершено',
  'done': 1,
  'total': 1,
  'result': result,
};
