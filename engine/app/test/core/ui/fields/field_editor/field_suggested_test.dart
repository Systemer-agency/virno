// Tests a field with a suggested value that the form focuses itself (the date
// of a new document, the name a dialog offers): typing replaces the value,
// including characters typed in the very frame of the focus, before the field
// selects its text after that frame (otherwise «27.11.20262026»).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';

/// The field appears when [shown] becomes true and takes the focus itself.
Future<FieldHarness> _field(
  WidgetTester tester,
  FieldMeta meta,
  Object? value,
) async {
  final shown = ValueNotifier(false);
  addTearDown(shown.dispose);
  await pumpHost(
    tester,
    ValueListenableBuilder(
      valueListenable: shown,
      builder: (_, on, _) => on
          ? FieldEditor(
              meta: meta,
              value: value,
              autofocus: true,
              selectOnAutofocus: true,
              onChanged: (_, _, {required commit}) {},
            )
          : const SizedBox(),
    ),
  );
  shown.value = true;
  // Pumps the frames that build the field and give it the focus, and no more.
  for (var i = 0; i < 3; i++) {
    await tester.pump();
    if (ScreenHarness(tester).field(meta.name).hasFocus) break;
  }
  return ScreenHarness(tester).field(meta.name);
}

void main() {
  for (final (meta, value, typed) in [
    (
      const FieldMeta(name: 'name', label: 'Назва', kind: FieldKind.string),
      'Моє підприємство',
      'Мій ТОВ',
    ),
    (
      const FieldMeta(name: 'date', label: 'Дата', kind: FieldKind.date),
      '2026-11-27',
      '15112026',
    ),
    (
      const FieldMeta(name: 'sum', label: 'Сума', kind: FieldKind.amount),
      '100',
      '250',
    ),
  ]) {
    testWidgets('${meta.label}: typed before the next frame replaces the '
        'suggested value', (tester) async {
      final field = await _field(tester, meta, value);
      expect(field.hasFocus, isTrue);
      final half = typed.length ~/ 2;
      await field.keys.typeAtCaret(typed.substring(0, half), settle: false);
      await field.settle();
      await field.keys.typeAtCaret(typed.substring(half));
      expect(field.text, typed);
    });

    testWidgets('${meta.label}: the web engine put the caret at the end of '
        'the focused field; typed before the next frame still replaces the '
        'value', (tester) async {
      final field = await _field(tester, meta, value);
      field.keys.caretToEndByPlatform();
      final half = typed.length ~/ 2;
      await field.keys.typeAtCaret(typed.substring(0, half), settle: false);
      await field.settle();
      await field.keys.typeAtCaret(typed.substring(half));
      expect(field.text, typed);
    });
  }
}
