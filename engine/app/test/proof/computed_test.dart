// Proof, point 6: a field the server marks `computed` with a `hint`. Enter
// skips it, it shows no input format and no picker button, and its hint says
// where the value comes from («Поле лише для читання чи `computed` не показує
// підказку формату введення … і кнопку вибору»).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/test_app.dart';
import 'proof_fixtures.dart';

const _hint = 'Дата дегустації плюс 90 днів витримки';

/// The act with «Дата розливу» after «Дата дегустації»; with [computed] the
/// server fills it.
JsonMap _meta({required bool computed}) {
  final header = [...tastingHeader()];
  header.insert(
    2,
    fieldOf(
      'bottledOn',
      'Дата розливу',
      'DATE',
      computed: computed,
      hint: computed ? _hint : null,
    ),
  );
  return tastingMeta(header: header);
}

Future<TestApp> _open(WidgetTester tester, {required bool computed}) => pumpApp(
  tester,
  proofRpc(
    meta: _meta(computed: computed),
    act: tastingAct(header: {'bottledOn': '2026-06-12'}),
  ),
  location: AppRoutes.document(actId),
);

/// The field that Enter moves the focus to from «Дата дегустації».
Future<String?> _afterTastedOn(TestApp app) async {
  final form = app.documentForm;
  await form.field('tastedOn').focus();
  await form.field('tastedOn').commit();
  return app.screen.focusedFieldName;
}

void main() {
  testWidgets('a plain date: Enter stops on it, it has a calendar', (
    tester,
  ) async {
    final app = await _open(tester, computed: false);
    expect(await _afterTastedOn(app), 'bottledOn');
    expect(app.documentForm.field('bottledOn').calendarButton, isShown);
  });

  testWidgets('computed: Enter passes it by, the hint says where the value '
      'comes from', (tester) async {
    final app = await _open(tester, computed: true);
    final field = app.documentForm.field('bottledOn');
    expect(field.text, '12.06.2026');
    expect(await _afterTastedOn(app), 'harvest');
    expect(field, showsTooltip(_hint));
  });

  // Found by the proof and fixed in the core since.
  group('found by the proof', () {
    testWidgets('computed: no input format and no picker button', (
      tester,
    ) async {
      final app = await _open(tester, computed: true);
      final field = app.documentForm.field('bottledOn');
      expect(field.calendarButton, isNotShown);
      expect(field.hintText, isNot('ДД.ММ.РРРР'));
    });
  });
}
