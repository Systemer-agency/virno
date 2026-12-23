import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/call_gate.dart';

void main() {
  test(
    'a second call while one runs is refused; both edges are told',
    () async {
      final edges = <bool>[];
      late final CallGate gate;
      gate = CallGate(onChange: () => edges.add(gate.running));
      final done = Completer<int>();
      final first = gate.run(() => done.future);
      expect(gate.running, isTrue);
      var called = false;
      expect(
        await gate.run(() async {
          called = true;
          return 2;
        }),
        isNull,
      );
      expect(called, isFalse);
      done.complete(1);
      expect(await first, 1);
      expect(gate.running, isFalse);
      expect(edges, [true, false]);
    },
  );

  test('a failed call frees the gate and rethrows', () async {
    final gate = CallGate();
    await expectLater(
      gate.run<int>(() async => throw StateError('x')),
      throwsStateError,
    );
    expect(gate.running, isFalse);
    expect(await gate.run(() async => 3), 3);
  });

  test('attempt keeps the error until the next try or its close', () async {
    var told = 0;
    final gate = CallGate(onChange: () => told++);
    expect(await gate.attempt<int>(() async => throw StateError('x')), isNull);
    expect(gate.error, isStateError);
    expect(await gate.attempt(() async => 1), 1);
    expect(gate.error, isNull);
    await gate.attempt<int>(() async => throw StateError('y'));
    gate.clearError();
    expect(gate.error, isNull);
    expect(told, greaterThan(0));
  });
}
