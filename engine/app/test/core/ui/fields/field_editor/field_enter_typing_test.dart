// Tests that no typed character is lost after Enter.
//
// On the web Enter moves the framework focus to the next field immediately, but
// the engine moves the DOM focus to that field's `input` only with the
// semantics update of a later frame. Until then the browser types the text of a
// key into the `input` of the field just left, where nothing takes it. If Enter
// changes a date, the form rebuilds before that frame, and «м. Київ» typed
// immediately after it would become «. Київ». The key itself still reaches the
// focused field, so the field types the character of a key whose text went
// elsewhere (`keepTypedKey`).
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/core/ui/focus_action_guard.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import 'field_editor_harness.dart';

const _fields = [
  FieldMeta(name: 'orderDate', label: 'Дата наказу', kind: FieldKind.date),
  FieldMeta(name: 'orderPlace', label: 'Місце', kind: FieldKind.string),
  FieldMeta(name: 'sum', label: 'Сума', kind: FieldKind.amount),
  FieldMeta(name: 'paid', label: 'Дата оплати', kind: FieldKind.date),
  FieldMeta(name: 'month', label: 'За місяць', kind: FieldKind.period),
];

/// A form of [_fields]: a committed value rebuilds the form, as a document
/// or the accounting policy card does.
class _Form extends StatefulWidget {
  const _Form({required this.values});

  final Map<String, Object?> values;

  @override
  State<_Form> createState() => _FormState();
}

class _FormState extends State<_Form> {
  @override
  Widget build(BuildContext context) => Scaffold(
    body: SizedBox(
      width: 400,
      child: Column(
        children: [
          for (final meta in _fields)
            FieldEditor(
              meta: meta,
              value: widget.values[meta.name],
              onChanged: (v, _, {required commit}) {
                widget.values[meta.name] = v;
                if (commit) setState(() {});
              },
            ),
        ],
      ),
    ),
  );
}

Future<(Map<String, Object?>, ScreenHarness)> _pump(WidgetTester tester) async {
  await initializeDateFormatting('uk_UA');
  // As main.dart: the engine's late «focus» the keeper noted is dropped.
  FocusActionGuard.install(tester.binding.platformDispatcher);
  addTearDown(FocusActionGuard.reset);
  final values = <String, Object?>{'orderDate': '2026-10-30'};
  await tester.pumpWidget(
    ProviderScope(
      overrides: [rpcProvider.overrideWithValue(standardRpc())],
      child: MaterialApp(
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        supportedLocales: const [Locale('uk', 'UA')],
        locale: const Locale('uk', 'UA'),
        home: _Form(values: values),
      ),
    ),
  );
  return (values, ScreenHarness(tester));
}

/// Types [text] into the field [name] and presses Enter: the field commits
/// and the framework focuses the next one. One frame, as the page has
/// before the next key.
Future<void> _typeAndEnter(ScreenHarness form, String name, String text) async {
  await form.field(name).enterText(text);
  await form.tester.testTextInput.receiveAction(TextInputAction.next);
  await form.tester.pump();
}

void main() {
  setUp(() => refKeepsTypedKeys = true);
  tearDown(() => refKeepsTypedKeys = false);

  testWidgets('«м. Київ» typed right after Enter changed a date stays '
      '«м. Київ», not «. Київ»', (tester) async {
    final (values, form) = await _pump(tester);
    await _typeAndEnter(form, 'orderDate', '271126');
    expect(form.focusedFieldName, 'orderPlace');
    // «м» comes while the input of the date still has the DOM focus.
    await typeWhileTheInputLags(
      form,
      'м. Київ',
      left: 'orderDate',
      keyOnly: {0},
    );
    await form.settle();
    expect(form.field('orderPlace').text, 'м. Київ');
    expect(values['orderDate'], '2026-11-27', reason: 'the date stays');
  });

  testWidgets('several keys before the input moved: all of them stay, in '
      'order, though the next keys came before the next task', (tester) async {
    final (_, form) = await _pump(tester);
    await _typeAndEnter(form, 'orderDate', '271126');
    await typeWhileTheInputLags(
      form,
      'м. Київ',
      left: 'orderDate',
      keyOnly: {0, 1, 2},
    );
    await form.settle();
    expect(form.field('orderPlace').text, 'м. Київ');
  });

  testWidgets('the digits of an amount and of a date typed right after '
      'Enter stay; a letter the amount does not take is not typed', (
    tester,
  ) async {
    final (values, form) = await _pump(tester);
    await _typeAndEnter(form, 'orderPlace', 'Київ');
    expect(form.focusedFieldName, 'sum');
    await typeWhileTheInputLags(
      form,
      'ф125',
      left: 'orderPlace',
      keyOnly: {0, 1},
    );
    await form.tester.testTextInput.receiveAction(TextInputAction.next);
    await form.tester.pump();
    expect(values['sum'], '125.00');
    expect(form.focusedFieldName, 'paid');

    await typeWhileTheInputLags(form, '010426', left: 'sum', keyOnly: {0, 1});
    await form.tester.testTextInput.receiveAction(TextInputAction.next);
    await form.tester.pump();
    expect(values['paid'], '2026-04-01');
    expect(form.focusedFieldName, 'month');

    await typeWhileTheInputLags(form, '0326', left: 'paid', keyOnly: {0});
    await form.field('month').commit();
    expect(values['month'], '2026-03');
  });

  testWidgets('a key whose text the browser types into the field itself is '
      'typed once', (tester) async {
    final (_, form) = await _pump(tester);
    await _typeAndEnter(form, 'orderDate', '271126');
    await typeWhileTheInputLags(form, 'Київ', left: 'orderDate');
    await form.settle();
    expect(form.field('orderPlace').text, 'Київ');
  });

  testWidgets('two Enter in a row: the second, a bare key while the browser '
      'still has the input of the field left, moves on too, and what is '
      'typed next goes into the field after it (keyboard-faults §2)', (
    tester,
  ) async {
    final (values, form) = await _pump(tester);
    await _typeAndEnter(form, 'orderDate', '271126');
    expect(form.focusedFieldName, 'orderPlace');
    // The second Enter: «next» of the browser does not come.
    await enterWhileTheInputLags(form, leftId: 'field:orderDate');
    expect(form.focusedFieldName, 'sum');
    await typeWhileTheInputLags(form, '125', left: 'orderDate', keyOnly: {0});
    await enterWhileTheInputLags(form, leftId: 'field:orderDate');
    expect(values['sum'], '125.00');
    expect(form.field('orderPlace').text, isEmpty);
    // Into a date and a month as well.
    expect(form.focusedFieldName, 'paid');
    await typeWhileTheInputLags(form, '010426', left: 'sum', keyOnly: {0});
    await enterWhileTheInputLags(form, leftId: 'field:sum');
    expect(values['paid'], '2026-04-01');
    expect(form.focusedFieldName, 'month');
    await typeWhileTheInputLags(form, '0326', left: 'paid', keyOnly: {0});
    await enterWhileTheInputLags(form, leftId: 'field:paid');
    expect(values['month'], '2026-03');
    await form.settle();
  });

  testWidgets('Enter after a list or a check box (no input has the DOM focus) '
      'moves on; an Enter whose input is the field\'s own is left to the '
      'action of the browser — not a second move', (tester) async {
    final (_, form) = await _pump(tester);
    await form.field('orderPlace').focus();
    await enterWhileTheInputLags(form, leftId: null);
    expect(form.focusedFieldName, 'sum');
    // The browser's input belongs to the field itself, so its «next» makes the
    // move.
    await enterWhileTheInputLags(form, leftId: 'field:sum');
    expect(form.focusedFieldName, 'sum');
    await form.settle();
  });

  testWidgets('a late «focus» of the browser for the field left does not '
      'take the focus back (keyboard-faults §1)', (tester) async {
    final (_, form) = await _pump(tester);
    await form.field('orderDate').focus();
    // The semantics update moved the DOM focus into the date the framework
    // focuses: the engine reports its «focus» in a timer that runs late.
    browserFocusesFocusedBox('field:orderDate');
    await _typeAndEnter(form, 'orderDate', '271126');
    browserFocusesFocusedBox('field:orderPlace');
    await typeWhileTheInputLags(form, 'м.', left: 'orderPlace');
    await lateFocusActionOf(form, 'field:orderDate');
    expect(form.focusedFieldName, 'orderPlace');
    await typeWhileTheInputLags(form, ' Київ', left: 'orderPlace');
    expect(form.field('orderPlace').text, 'м. Київ');
    // A «focus» the user causes (a click into the date) is not noted as
    // redundant, so it still takes the focus there.
    await lateFocusActionOf(form, 'field:orderDate');
    expect(form.focusedFieldName, 'orderDate');
    await form.settle();
  });
}
