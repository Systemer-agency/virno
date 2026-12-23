// Failed providers are remembered and asked again on «сервер міг змінитися»
// (`main.dart`): Riverpod does not retry them silently, and a page that showed
// «Повторити» while the server was down shows its data once the server answers
// again.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

void main() {
  test(
    'a provider that failed is reloaded once; one that loaded is not',
    () async {
      var down = true;
      var calls = 0;
      var okCalls = 0;
      final flaky = FutureProvider<int>((ref) async {
        calls++;
        if (down) {
          throw const RpcException(code: RpcErrorCode.network, message: '—');
        }
        return 7;
      });
      final fine = FutureProvider<int>((ref) async => ++okCalls);
      final requests = FailedRequests();
      final container = ProviderContainer(
        observers: [requests],
        retry: (_, _) => null,
      );
      addTearDown(container.dispose);
      container
        ..listen(flaky, (_, _) {})
        ..listen(fine, (_, _) {});
      await expectLater(container.read(flaky.future), throwsA(anything));
      expect(await container.read(fine.future), 1);
      expect(requests.failedIn(container), {flaky});

      down = false;
      requests.reload(container);
      expect(await container.read(flaky.future), 7);
      expect(calls, 2);
      expect(okCalls, 1, reason: 'what loaded stays');
      expect(requests.failedIn(container), isEmpty);

      // Nothing has failed since, so there is nothing to reload.
      requests.reload(container);
      await container.read(flaky.future);
      expect(calls, 2);
    },
  );
}
