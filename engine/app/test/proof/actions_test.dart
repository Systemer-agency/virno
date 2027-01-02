// Proof, point 4: a command added to the type's `actions` is a button on the
// form, and the act's `availableActions` decides whether it runs. When
// unavailable, the button is greyed with the server's reason in its tooltip,
// and its key reports the reason; when available, the button calls the
// command's method.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/fake_rpc.dart';
import '../support/test_app.dart';
import 'proof_fixtures.dart';

const _label = 'Оцінити всі зразки';
const _hint = 'Ставить кожному сорту середній бал комісії';
const _reason = 'Комісія ще не поставила жодної оцінки';

final _meta = tastingMeta(
  actions: tastingActions(
    extra: [
      {
        'id': rateAll,
        'label': _label,
        'method': rateAll,
        'scope': 'ITEM',
        'hint': _hint,
      },
    ],
  ),
);

FakeRpc _rpc({required bool enabled}) =>
    proofRpc(
      meta: _meta,
      act: tastingAct(
        availableActions: [
          {
            'id': rateAll,
            'enabled': enabled,
            'reason': enabled ? null : _reason,
          },
        ],
      ),
    )..on(rateAll, (p) {
      final doc = asJsonMap(p['doc']);
      return {
        ...doc,
        'header': {...asJsonMap(doc['header']), 'verdict': 'EXCELLENT'},
      };
    });

void main() {
  testWidgets('without the command in actions there is no button', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      proofRpc(),
      location: AppRoutes.document(actId),
    );
    expect(app.documentForm.command(rateAll), isNotShown);
  });

  testWidgets('unavailable: the button is there, greyed, the reason in its '
      'tooltip; its key says the reason', (tester) async {
    final rpc = _rpc(enabled: false);
    final app = await pumpApp(tester, rpc, location: AppRoutes.document(actId));
    final form = app.documentForm;
    final button = form.command(rateAll);
    expect(button, isShown);
    expect(button.label, startsWith(_label));
    expect(button.isEnabled, isFalse);
    expect(button.tooltip, _reason);

    await button.tap();
    expect(rpc.count(rateAll), 0);

    // Alt+F is the key of the module's first command.
    await form.runFirstCommand();
    expect(rpc.count(rateAll), 0);
    expect(app.screen.snack.message, _reason);
  });

  // «Заповнити» of a payment needs «За місяць». Alt+F pressed right after Enter
  // in that field, before the server answers the edit, must not report
  // «Заповніть поля: За місяць» and do nothing.
  testWidgets('the key of the command pressed before the answer to the last '
      'edit waits for it and runs the command', (tester) async {
    JsonMap available(bool enabled) => {
      'id': rateAll,
      'enabled': enabled,
      'reason': enabled ? null : _reason,
    };
    final rpc =
        proofRpc(
            meta: _meta,
            act: tastingAct(availableActions: [available(false)]),
          )
          ..on(rateAll, (p) => asJsonMap(p['doc']))
          // The server answers the edit a while later: the command can run.
          ..on('doc.recalculate', (p) async {
            await Future<void>.delayed(const Duration(seconds: 2));
            return {
              ...asJsonMap(p['doc']),
              'availableActions': [available(true)],
            };
          });
    final app = await pumpApp(tester, rpc, location: AppRoutes.document(actId));
    final form = app.documentForm;
    // Frames as in a real build: the response arrives after the frame.
    HarnessSettle.framesOnly();
    expect(form.command(rateAll).isEnabled, isFalse);

    // The edit is committed (Enter), and the key comes before the response.
    await form.field('taster').commitText('Олена Сомельєренко');
    expect(rpc.count('doc.recalculate'), 1);
    await form.runFirstCommand();
    expect(rpc.count(rateAll), 0);
    expect(app.screen.snackMessages, isEmpty);

    // The answer is here: the command runs.
    await form.pump(const Duration(seconds: 2));
    await form.settle();
    expect(rpc.count(rateAll), 1);
    expect(app.screen.snackMessages, isNot(contains(_reason)));
  });

  testWidgets('available: the button runs the method of the command', (
    tester,
  ) async {
    final rpc = _rpc(enabled: true);
    final app = await pumpApp(tester, rpc, location: AppRoutes.document(actId));
    final form = app.documentForm;
    final button = form.command(rateAll);
    expect(button.isEnabled, isTrue);
    expect(button.tooltip, 'Оцінити всі зразки (Alt+F). $_hint');
    expect(form.field('verdict').text, 'Добре');

    await button.tap();

    expect(rpc.count(rateAll), 1);
    final sent = asJsonMap(rpc.lastParams(rateAll)['doc']);
    expect((sent['id'], sent['type']), (actId, tastingType));
    // The form's document is the one in the server's response.
    expect(form.field('verdict').text, 'Відмінно');
    expect(
      app.screen.snack.message,
      '«$_label»: виконано, документ не записано',
    );
  });
}
