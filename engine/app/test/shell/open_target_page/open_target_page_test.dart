// The screen link `/open?t=<ціль>` («Ціль і форма з готовим вмістом»): the API
// target opens the same screen the menu opens, after the server has said the
// user may open it (`ui.target.resolve`), and the address becomes the address
// of the screen. A target that does not open gets a page that says why. The
// programmatic way in (`TargetOpener.open`) shows the same page over the
// current one and tells the caller the outcome.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/shell/target_opener.dart';

import '../../features/inventory/costing_check_page/costing_check_page_harness.dart';
import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import 'open_target_page_harness.dart';

/// The server allows every target, or returns [answer] for it.
FakeRpc _rpc({JsonMap Function(JsonMap target)? answer}) => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..on('ui.target.resolve', (p) {
    final target = asJsonMap(asJsonList(p['targets']).first);
    return {
      'items': [
        answer?.call(target) ??
            {
              'target': target,
              'exists': true,
              'available': true,
              'label': 'Екран',
              'link': '/#/open?t=…',
              'shown': true,
            },
      ],
      'org': p['org'],
      'notes': <Object?>[],
    };
  });

String _link(Target t) => openTargetLocation(t);

void main() {
  testWidgets('a link opens the screen of its target and its address replaces '
      'the address of the link', (tester) async {
    final rpc = _rpc();
    const target = DocumentJournalTarget(type: 'trade.sales_invoice');
    final app = await pumpApp(tester, rpc, location: _link(target));
    expect(app.location, '/documents?type=trade.sales_invoice');
    expect(app.journal, isShown);
    // The server was asked about this target, in the menu of the organization
    // the user works in.
    expect(rpc.lastParams('ui.target.resolve'), {
      'targets': [target.toJson()],
      'org': orgId,
    });
  });

  testWidgets('a link to a document opens its form', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: _link(const DocumentTarget(invoiceId)),
    );
    expect(app.location, '/documents/$invoiceId');
    expect(app.documentForm.title, startsWith('Реалізація товарів і послуг'));
  });

  testWidgets('a target the person may not open is a page with the reason of '
      'the server and «На головну», reachable from the keyboard', (
    tester,
  ) async {
    const reason =
        'Немає права «Перегляд» для журналу «Списання з банківського рахунку»';
    final app = await pumpApp(
      tester,
      _rpc(
        answer: (t) => {
          'target': t,
          'exists': true,
          'available': false,
          'label': 'Журнал',
          'reason': reason,
        },
      ),
      location: _link(const DocumentJournalTarget(type: 'cash.bank_payment')),
    );
    final page = app.harness(OpenTargetPageHarness.kind);
    expect(page.reason, reason);
    expect(app.location, startsWith('/open?t='));
    expect(page.homeButton.hasFocus, isTrue);
    await page.keys.enter();
    expect(app.location, '/');
  });

  testWidgets('a target that is not there says so', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(
        answer: (t) => {
          'target': t,
          'exists': false,
          'available': false,
          'reason': 'Немає типу документа «trade.hologram»',
        },
      ),
      location: _link(const NewDocumentTarget('trade.hologram')),
    );
    expect(
      app.screen.openTargetPage.reason,
      'Немає типу документа «trade.hologram»',
    );
  });

  testWidgets('a damaged link and a kind this version does not know are '
      'explained without asking the server', (tester) async {
    final rpc = _rpc();
    var app = await pumpApp(tester, rpc, location: '/open?t=%25%25%25');
    expect(app.screen.openTargetPage.reason, contains('пошкоджене'));
    app = await pumpApp(
      tester,
      rpc,
      // {"kind":"HOLOGRAM"}
      location: '/open?t=eyJraW5kIjoiSE9MT0dSQU0ifQ',
    );
    expect(
      app.screen.openTargetPage.reason,
      contains('у цій версії програми не відкривається'),
    );
    app = await pumpApp(tester, rpc, location: '/open');
    expect(app.screen.openTargetPage.reason, contains('не містить'));
    expect(rpc.count('ui.target.resolve'), 0);
  });

  testWidgets('fields the server does not accept (1001) are explained with its '
      'words', (tester) async {
    final rpc = _rpc()
      ..onError(
        'ui.target.resolve',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка у вхідних даних',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'targets[0].params',
                'message':
                    'Звіт «Оборотно-сальдова відомість» не має параметра «foo»',
              },
            ],
          },
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: _link(
        const ReportTarget('trial_balance', params: {'foo': 'x'}),
      ),
    );
    expect(
      app.screen.openTargetPage.reason,
      'Посилання пошкоджене: Звіт «Оборотно-сальдова відомість» не має '
      'параметра «foo»',
    );
  });

  testWidgets('a server that did not answer: the error with «Повторити», and '
      'the link opens on retry', (tester) async {
    final rpc = _rpc()
      ..onError(
        'ui.target.resolve',
        const RpcException(
          code: RpcErrorCode.network,
          message: 'Сервер недоступний',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: _link(const ChartOfAccountsTarget()),
    );
    final page = app.screen.openTargetPage;
    expect(page.error, isShown);
    expect(app.location, startsWith('/open?t='));
    rpc.on(
      'ui.target.resolve',
      (p) => {
        'items': [
          {
            'target': asJsonList(p['targets']).first,
            'exists': true,
            'available': true,
          },
        ],
        'notes': <Object?>[],
      },
    );
    await page.error.retry();
    expect(app.location, '/accounts');
  });

  // Access fails closed: a response without the target opens nothing.
  testWidgets('an answer of the server without the target opens nothing', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('ui.target.resolve', {
        'items': <Object?>[],
        'notes': <Object?>[],
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: _link(const ChartOfAccountsTarget()),
    );
    expect(
      app.harness(OpenTargetPageHarness.kind).reason,
      'Сервер не підтвердив цей екран',
    );
    expect(app.location, startsWith('/open?t='));
  });

  testWidgets('a server without `ui.target.resolve` lets the link through: the '
      'screen itself asks the server', (tester) async {
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final app = await pumpApp(
      tester,
      rpc,
      location: _link(const DocumentTarget(invoiceId)),
    );
    expect(app.location, '/documents/$invoiceId');
  });

  testWidgets(
    'a processor whose screen is a page of its module opens that page, as its item does',
    (tester) async {
      final rpc = _rpc()
        ..onValue('inventory.costing.check', {
          'ok': true,
          'diffs': <Object?>[],
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: _link(const ProcessorTarget('inventory.costing.check')),
      );
      expect(app.location, '/inventory/costing-check');
      expect(app.harness(CostingCheckPageHarness.kind).ok, isShown);
    },
  );

  testWidgets('the way in for a module opens the target over the current page '
      'and says what became of it', (tester) async {
    final app = await pumpApp(tester, _rpc());
    final opener = app.container.read(targetOpenerProvider);
    final opened = opener.open(const DocumentTarget(invoiceId));
    await tester.pumpAndSettle();
    final outcome = await opened;
    expect(outcome, isA<TargetOpened>());
    expect((outcome as TargetOpened).location, '/documents/$invoiceId');
    expect(outcome.label, 'Екран');
    expect(app.location, '/documents/$invoiceId');
    // Esc closes the form and returns to where the user was.
    await app.documentForm.close();
    expect(app.location, '/');
  });

  testWidgets('the way in for a module hears the refusal', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(
        answer: (t) => {
          'target': t,
          'exists': true,
          'available': false,
          'reason': 'Немає права',
        },
      ),
    );
    final refused = app.container
        .read(targetOpenerProvider)
        .open(const ChartOfAccountsTarget());
    await tester.pumpAndSettle();
    final outcome = await refused;
    expect((outcome as TargetRefused).reason, 'Немає права');
    expect(app.screen.openTargetPage.reason, 'Немає права');
  });
}
