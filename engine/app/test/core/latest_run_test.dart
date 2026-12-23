import 'dart:async';

import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/latest_run.dart';

void main() {
  test('waits after a change, never overlaps, keeps the last result', () {
    fakeAsync((async) {
      var inputs = 'a';
      final calls = <String>[];
      final answers = <Completer<String>>[];
      final run = LatestRun<String>(
        delay: const Duration(milliseconds: 300),
        inputs: () => inputs,
        run: () {
          calls.add(inputs);
          final c = Completer<String>();
          answers.add(c);
          return c.future;
        },
      );
      run.schedule(immediate: true);
      expect(run.running, isTrue);
      answers.last.complete('A');
      async.flushMicrotasks();
      expect(run.result, 'A');
      expect(run.shown, 'a');

      // A change waits for the delay.
      inputs = 'b';
      run.schedule();
      async.elapse(const Duration(milliseconds: 200));
      expect(calls, ['a']);
      async.elapse(const Duration(milliseconds: 100));
      expect(calls, ['a', 'b']);
      expect(run.result, 'A', reason: 'the old result stays while it runs');

      // A change during a run requests another run after it, once.
      inputs = 'c';
      run.schedule(immediate: true);
      expect(calls, ['a', 'b']);
      answers.last.complete('B');
      async.flushMicrotasks();
      expect(calls, ['a', 'b', 'c']);
      answers.last.complete('C');
      async.flushMicrotasks();
      expect(run.result, 'C');
      expect(run.running, isFalse);

      // The same inputs are not run again.
      run.schedule();
      async.elapse(const Duration(seconds: 1));
      expect(calls, ['a', 'b', 'c']);
      run.dispose();
    });
  });

  test('an error stays until a success; not ready — nothing runs', () {
    fakeAsync((async) {
      var ready = false;
      var fail = true;
      final run = LatestRun<int>(
        delay: Duration.zero,
        inputs: () => '${DateTime.now().microsecondsSinceEpoch}',
        ready: () => ready,
        run: () async => fail ? throw StateError('x') : 1,
      );
      run.schedule(immediate: true);
      expect(run.running, isFalse);
      ready = true;
      run.schedule(immediate: true);
      async.flushMicrotasks();
      expect(run.error, isStateError);
      fail = false;
      run.schedule(immediate: true);
      async.flushMicrotasks();
      expect(run.error, isNull);
      expect(run.result, 1);
      run.dispose();
    });
  });
}
