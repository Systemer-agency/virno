// The error states of core/ui/error_view/error_view.dart: the error of a page
// or a block (`ErrorPanel`, «Повторити») and the banner of a failed action
// above a form (`ErrorBanner`, «Закрити»).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/error_view/error_view.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

Future<ScreenHarness> _pump(WidgetTester tester, Widget child) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(body: child),
    ),
  );
  return ScreenHarness(tester);
}

void main() {
  testWidgets('ErrorPanel shows the error and retries', (tester) async {
    var retries = 0;
    final screen = await _pump(
      tester,
      ErrorPanel(
        error: const UserError('Не вдалося завантажити довідник'),
        onRetry: () => retries++,
      ),
    );
    final ErrorPanelHarness panel = screen.first(ErrorPanelHarness.kind);
    expect(panel.message, 'Не вдалося завантажити довідник');
    expect(panel.canRetry, isTrue);
    await panel.retry();
    expect(retries, 1);
  });

  // A page the user may not see shows «Немає доступу» with the server's text,
  // not the login screen or «не знайдено».
  testWidgets('ErrorPanel of 1007 FORBIDDEN is «Немає доступу»', (
    tester,
  ) async {
    var retries = 0;
    const text =
        'Немає права «Перегляд» для документів «Списання з банківського рахунку». '
        'Зверніться до адміністратора бази.';
    final screen = await _pump(
      tester,
      ErrorPanel(
        error: const RpcException(
          code: RpcErrorCode.auth,
          message: text,
          data: {'kind': 'FORBIDDEN', 'reason': 'NO_PERMISSION'},
        ),
        onRetry: () => retries++,
      ),
    );
    final ErrorPanelHarness panel = screen.first(ErrorPanelHarness.kind);
    expect(panel.isNoAccess, isTrue);
    expect(panel, showsText('Немає доступу'));
    expect(panel, showsText(text));
    expect(panel.message, text);
    expect(panel.canRetry, isTrue);
    await panel.retry();
    expect(retries, 1);
  });

  testWidgets('ErrorPanel of another error is not «Немає доступу»', (
    tester,
  ) async {
    final screen = await _pump(
      tester,
      const ErrorPanel(
        error: RpcException(
          code: RpcErrorCode.notFound,
          message: 'Документ не знайдено',
        ),
      ),
    );
    final ErrorPanelHarness panel = screen.first(ErrorPanelHarness.kind);
    expect(panel.isNoAccess, isFalse);
    expect(panel, hidesText('Немає доступу'));
  });

  // On a phone held in landscape (844×390), a page that failed to load leaves
  // the panel only the height under the top bar and the page title, which the
  // message, its lines and «Повторити» would overflow by 2–32 px, so the panel
  // scrolls.
  testWidgets('ErrorPanel of a page lower than its text scrolls to '
      '«Повторити» without an overflow', (tester) async {
    var retries = 0;
    final screen = await _pump(
      tester,
      Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: 844,
          height: 160,
          child: ErrorPanel(
            error: const RpcException(
              code: 1001,
              message: 'Не вдалося завантажити сторінку',
              data: {
                'messages': [
                  {'field': 'period', 'message': 'Вкажіть період'},
                  {'field': 'org', 'message': 'Вкажіть організацію'},
                  {'field': 'base', 'message': 'Базу не відкрито'},
                ],
              },
            ),
            onRetry: () => retries++,
          ),
        ),
      ),
    );
    final ErrorPanelHarness panel = screen.first(ErrorPanelHarness.kind);
    expect(panel.details, hasLength(3));
    expect(panel.rect.height, 160);
    await panel.retryButton.ensureVisible();
    expect(panel.retryButton.rect.bottom, lessThanOrEqualTo(160));
    await panel.retry();
    expect(retries, 1);
  });

  testWidgets('a page that failed to load on a phone held landscape: no '
      'overflow, «Повторити» is reached', (tester) async {
    final rpc = standardRpc()
      ..onError(
        'infobase.list',
        RpcException(
          code: 1001,
          message: 'Не вдалося прочитати перелік баз',
          // All field errors of a 1001 come together («API»).
          data: {
            'messages': [
              for (var i = 1; i <= 8; i++)
                {'field': 'base$i', 'message': 'База № $i недоступна'},
            ],
          },
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/admin/base',
      window: WindowSize.phoneLandscape,
    );
    final panel = app.harness(ErrorPanelHarness.kind);
    expect(panel.message, 'Не вдалося прочитати перелік баз');
    expect(panel.details, hasLength(8));
    await panel.retryButton.ensureVisible();
    expect(
      panel.retryButton.rect.bottom,
      lessThanOrEqualTo(WindowSize.phoneLandscape.height),
    );
    await panel.retry();
    expect(rpc.count('infobase.list'), greaterThan(1));
  });

  testWidgets('ErrorPanel with room is centred as before; the compact one '
      'starts at the top', (tester) async {
    var screen = await _pump(
      tester,
      const SizedBox(
        width: 800,
        height: 600,
        child: ErrorPanel(error: UserError('Не вдалося завантажити')),
      ),
    );
    var panel = screen.first(ErrorPanelHarness.kind);
    expect(panel.messageRect.center.dy, closeTo(300, 1));
    screen = await _pump(
      tester,
      const SizedBox(
        width: 800,
        height: 600,
        child: ErrorPanel(
          error: UserError('Не вдалося завантажити'),
          compact: true,
        ),
      ),
    );
    panel = screen.first(ErrorPanelHarness.kind);
    expect(panel.message, 'Не вдалося завантажити');
    expect(panel.messageRect.top, lessThan(40));
  });

  testWidgets('ErrorPanel inside a column of unbounded height lays out as '
      'its content', (tester) async {
    final screen = await _pump(
      tester,
      const SingleChildScrollView(
        child: Column(
          children: [
            ErrorPanel(error: UserError('Не вдалося завантажити')),
            Text('нижче'),
          ],
        ),
      ),
    );
    expect(screen.first(ErrorPanelHarness.kind).rect.height, lessThan(200));
    expect(screen, showsText('нижче'));
  });

  testWidgets('ErrorBanner is the error notice and closes', (tester) async {
    var closed = 0;
    final screen = await _pump(
      tester,
      ErrorBanner(
        error: const UserError('Документ не збережено'),
        onClose: () => closed++,
      ),
    );
    final ErrorBannerHarness banner = screen.first(ErrorBannerHarness.kind);
    expect(banner.message, 'Документ не збережено');
    expect(banner.details, isEmpty);
    expect(banner.isStrip, isFalse);
    await banner.close();
    expect(closed, 1);
  });

  testWidgets('ErrorBanner is the error banner with field messages', (
    tester,
  ) async {
    final screen = await _pump(
      tester,
      ErrorBanner(
        key: const Key('error'),
        error: const RpcException(
          code: 1001,
          message: 'Помилки у полях',
          data: {
            'messages': [
              {'field': 'date', 'message': 'Вкажіть дату'},
            ],
          },
        ),
        onClose: () {},
      ),
    );
    final banner = screen.byKey(NoticeBannerHarness.kind, const Key('error'));
    expect(banner.tone, StatusTone.error);
    expect(screen, showsText('Помилки у полях'));
    expect(screen, showsText('• Вкажіть дату'));
    expect(screen, showsTooltip('Закрити'));
  });

  // No platform or library text («Bad state: …», «Error», «RpcException(…)»)
  // ever reaches a user. This group locks that in for describeError, which
  // every error view, snack bar and banner goes through
  // (test/architecture/error_text_test.dart checks that they do).
  group('the text of an error is Ukrainian', () {
    final english = RegExp('[A-Za-z]{2,}');
    final foreign = <Object>[
      StateError('Using "ref" when a widget is about to be unmounted'),
      ArgumentError('not a matrix'),
      Exception('Error'),
      'Error',
      const FormatException('Unexpected character'),
      const RpcException(code: -32601, message: 'Method not found'),
      const RpcException(code: 1004, message: ''),
      const UserError('Something went wrong'),
      AssertionError('failed'),
      StateError('PNG не закодовано'),
      Exception('Не вдалося'),
    ];
    for (final error in foreign) {
      test('${error.runtimeType}: $error', () {
        expect(describeError(error), isNot(contains(english)));
        expect(errorSnackText(error), isNot(contains(english)));
      });
    }

    test('a Ukrainian text of the error itself is shown as it is', () {
      expect(
        describeError(const _OwnError('Браузер заблокував вікно')),
        'Браузер заблокував вікно',
      );
      expect(describeError(const UserError('Вкажіть дату')), 'Вкажіть дату');
      expect(
        describeError(
          const RpcException(code: 1004, message: 'Документ не знайдено'),
        ),
        'Документ не знайдено',
      );
      expect(
        describeError(const FormatException('Некоректне число: «1,2,3»')),
        'Некоректні дані від сервера: Некоректне число: «1,2,3»',
      );
    });

    testWidgets('an error page of a fault of the program says so in '
        'Ukrainian; the fault itself goes into a bug report', (tester) async {
      ClientDiagnostics.instance.clear();
      final screen = await _pump(
        tester,
        ErrorPanel(error: StateError('Bad state: unmounted')),
      );
      final ErrorPanelHarness panel = screen.first(ErrorPanelHarness.kind);
      expect(panel.message, unexpectedErrorText);
      expect(screen, showsTextContaining('Bad state', times: 0));
      final recorded = ClientDiagnostics.instance.errors.last!;
      expect(recorded.message, contains(unexpectedErrorText));
      expect(recorded.message, contains('Bad state: unmounted'));
    });
  });
}

/// A client error that describes itself in Ukrainian, like `PdfOpenFailure` or
/// `HelpUnavailable`.
class _OwnError implements Exception {
  const _OwnError(this.message);

  final String message;

  @override
  String toString() => message;
}
