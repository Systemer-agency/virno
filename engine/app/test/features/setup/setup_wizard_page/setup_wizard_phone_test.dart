// Checks the «Нова організація» wizard on a phone: the steps are in a line
// above the step, not in a column of 240 px, the fields take the width of the
// screen, «Далі» is visible under the messages, and in landscape the fields of
// «Реквізити» are visible. A step that a module adds (`setupPart`) is a step in
// the line like the core ones; the module is made up for the test.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Size;
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/features/setup/setup_fields.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_slots.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'setup_wizard_page_harness.dart';

const _parcelStep = SetupStep('test_parcels', 'Посилки', order: 35);

/// A step of a module the program does not have, between «Система
/// оподаткування» and «Облікова політика».
final _module = ClientModule(
  'test_phone',
  label: 'Тестовий модуль',
  contributes: [
    setupPart.add(
      SetupPart(
        _parcelStep,
        body: (ctx) => ctx.form([
          setupTextField('modules.test_phone.carrier', 'Перевізник посилок'),
        ]),
      ),
    ),
  ],
);

FakeRpc _rpc() => standardRpc()
  ..onValue('setup.draft.get', {'draft': null})
  ..onValue('setup.draft.set', {});

Future<SetupWizardPageHarness> _open(WidgetTester tester, Size window) async {
  final app = await pumpApp(
    tester,
    _rpc(),
    location: '/setup',
    modules: [...clientModules, _module],
    window: window,
  );
  return app.harness(SetupWizardPageHarness.kind);
}

void main() {
  testWidgets('a phone: the steps — those of a module too — stand in a line '
      'over the step and the fields take the width of the screen', (
    tester,
  ) async {
    final w = await _open(tester, WindowSize.phone);
    expect(w.stepsInLine, isTrue);
    expect(w.stepNames, containsAllInOrder(['tax', 'test_parcels', 'policy']));
    await w.chooseKind('llc');
    await w.next();
    final name = w.input('requisites.fullName');
    expect(name.rect.width, greaterThan(WindowSize.phone.width / 2));
    // «Далі» with the empty fields: the messages, and «Далі» in sight
    await w.next();
    expect(w, showsText('Не заповнено поле «Місцезнаходження»'));
    expect(w.nextButton.isVisible, isTrue);
  });

  testWidgets('a phone: a step of the line opens the step, the line follows '
      'the current step', (tester) async {
    final w = await _open(tester, WindowSize.phone);
    await w.chooseKind('llc');
    await w.next();
    await w.type(
      'requisites.fullName',
      'Товариство з обмеженою відповідальністю «Моя тестова»',
    );
    await w.type('requisites.code', '34554325');
    await w.type('requisites.address', 'м. Київ, вул. Прикладна, 1');
    await w.type('requisites.directorName', 'Олена ТЕСТОВА');
    await w.type('requisites.accountantName', 'Ірина ПРИКЛАДНА');
    await w.next();
    await w.next();
    // Checks the module's step and its field, and that the line shows the step.
    expect(w.stepTitle, contains('Посилки'));
    expect(w.stepInSight('test_parcels'), isTrue);
    expect(w.input('modules.test_phone.carrier'), isShown);
    // Back to the first step by the line.
    final first = w.step('kind');
    await first.ensureVisible();
    await first.tap();
    expect(w.stepTitle, contains('Вид суб'));
    expect(w.stepInSight('kind'), isTrue);
  });

  testWidgets('a phone held sideways: the fields of «Реквізити» are there, '
      'the tables of the step under them in the scroll', (tester) async {
    final w = await _open(tester, WindowSize.phoneLandscape);
    expect(w.stepsInLine, isFalse);
    await w.chooseKind('llc');
    await w.next();
    expect(w.input('requisites.fullName').isVisible, isTrue);
    await w.type('requisites.address', 'м. Київ, вул. Прикладна, 1');
    expect(w, showsText('м. Київ, вул. Прикладна, 1'));
  });

  testWidgets('a tablet keeps the list of the steps beside the step', (
    tester,
  ) async {
    final w = await _open(tester, WindowSize.tablet);
    expect(w.stepsInLine, isFalse);
    expect(w.stepNames, contains('test_parcels'));
  });
}
