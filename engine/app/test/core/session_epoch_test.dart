// The answers kept for a session (`keepForSession`) and the diagnostics of a
// session: a new session forgets both, and the answer to a call of the previous
// one is not remembered.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/prepared_forms.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/session_epoch.dart';

void main() {
  late ClientDiagnostics diagnostics;
  late ProviderContainer container;
  var reads = 0;
  final kept = FutureProvider.autoDispose<int>((ref) async {
    keepForSession(ref);
    return ++reads;
  });

  setUp(() {
    reads = 0;
    diagnostics = ClientDiagnostics();
    container = ProviderContainer(
      overrides: [clientDiagnosticsProvider.overrideWithValue(diagnostics)],
    );
    addTearDown(container.dispose);
  });

  test('a kept answer outlives its readers within the session', () async {
    final sub = container.listen(kept, (_, _) {});
    expect(await container.read(kept.future), 1);
    sub.close();
    await container.pump();
    // Nobody reads it, but the session goes on, so the answer stays the same.
    expect(container.read(kept).value, 1);
    expect(reads, 1);
  });

  test('a new session: the answer nobody reads goes, the next reader gets '
      'none of the previous one while it loads', () async {
    final sub = container.listen(kept, (_, _) {});
    expect(await container.read(kept.future), 1);
    sub.close();
    await container.pump();
    container.read(sessionEpochProvider.notifier).next();
    await container.pump();
    final first = container.read(kept);
    expect(first.hasValue, isFalse, reason: '$first');
    expect(await container.read(kept.future), 2);
  });

  test('a new session: the answer on the screen loads again', () async {
    container.listen(kept, (_, _) {});
    expect(await container.read(kept.future), 1);
    container.read(sessionEpochProvider.notifier).next();
    expect(await container.read(kept.future), 2);
  });

  test('a new session: an answer whose only reader is paused (a page under '
      'another one) loads again when the reader comes back', () async {
    final sub = container.listen(kept, (_, _) {});
    expect(await container.read(kept.future), 1);
    sub.pause();
    container.read(sessionEpochProvider.notifier).next();
    await container.pump();
    sub.resume();
    await container.pump();
    expect(await container.read(kept.future), 2);
    expect(reads, 2);
  });

  test('a new session: a prepared form nobody opened is not the next '
      'person\'s (the address with its key in the history of the browser)', () {
    final heard = <PreparedFormOutcome>[];
    final forms = container.read(preparedFormsProvider);
    final key = forms.put(
      PreparedFormKind.document,
      'trade.sales_invoice',
      const {'comment': 'Олегова реалізація'},
      onOutcome: heard.add,
    );
    container.read(sessionEpochProvider.notifier).next();
    expect(forms.claim(key, PreparedFormKind.document), isNull);
    expect(heard.single, isA<PreparedFormRefused>());
  });

  test('a new session forgets the calls and the errors, and a call of the '
      'previous one that ends after it is not remembered', () {
    final started = diagnostics.session;
    diagnostics
      ..recordCall(
        method: 'doc.post',
        params: const {},
        startedAt: DateTime.now(),
        duration: Duration.zero,
        errorCode: 1003,
        errorMessage: 'Недостатньо залишку',
        session: started,
      )
      ..recordError('snack', 'Недостатньо залишку');
    var heard = 0;
    diagnostics.changes.addListener(() => heard++);
    container.read(sessionEpochProvider.notifier).next();
    expect(diagnostics.rpcCalls.length, 0);
    expect(diagnostics.errors.length, 0);
    expect(heard, 1);
    diagnostics.recordCall(
      method: 'catalog.list',
      params: const {},
      startedAt: DateTime.now(),
      duration: Duration.zero,
      errorCode: 1007,
      errorMessage: 'Вхід не виконано',
      session: started,
    );
    expect(diagnostics.rpcCalls.length, 0);
    diagnostics.recordCall(
      method: 'catalog.list',
      params: const {},
      startedAt: DateTime.now(),
      duration: Duration.zero,
      session: diagnostics.session,
    );
    expect(diagnostics.rpcCalls.length, 1);
  });
}
