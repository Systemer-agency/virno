// The window of a desktop build whose local `ledgerd` did not start: the
// accountant sees why and can retry without restarting the program.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/local_backend/local_backend.dart';
import 'package:oblik/shell/local_backend_error/local_backend_error.dart';

import '../../harness_core/harness.dart';
import 'local_backend_error_harness.dart';

void main() {
  testWidgets('the reason, the output of ledgerd and a retry', (tester) async {
    var retries = 0;
    await tester.pumpWidget(
      LocalBackendError(
        failure: const LocalBackendFailed(
          'Сервер обліку завершився під час запуску (код 1).',
          output: ['ПОМИЛКА: тека даних зайнята'],
        ),
        onRetry: () async => retries++,
      ),
    );
    final screen = ScreenHarness(tester);
    final LocalBackendErrorHarness error = screen.localBackendError;
    expect(error, isShown);
    expect(screen, showsText('Сервер обліку не запустився'));
    expect(
      screen,
      showsText('Сервер обліку завершився під час запуску (код 1).'),
    );
    expect(screen, showsText('ПОМИЛКА: тека даних зайнята'));

    await error.retry();
    expect(retries, 1);
    expect(error.retryButton, isShown);
  });

  testWidgets('a portable file that cannot be read: its own title', (
    tester,
  ) async {
    await tester.pumpWidget(
      LocalBackendError(
        title: 'Програма не запустилась',
        failure: const LocalBackendFailed(
          'Файл портативного режиму /media/stick/chekchek/chekchek.portable.json '
          'не прочитано: це не JSON',
        ),
        onRetry: () async {},
      ),
    );
    final screen = ScreenHarness(tester);
    expect(screen.localBackendError, isShown);
    expect(screen, showsText('Програма не запустилась'));
    expect(screen, isNot(showsText('Сервер обліку не запустився')));
  });
}
