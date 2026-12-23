// Tests `DsCompositeField`, a value of several parts (an address) in one line
// of the form. F4, Enter, Space and a click open the dialog of the parts, which
// are ordinary fields; a typed character or F2 types the value as one line;
// Ctrl+Enter applies the parts, and Esc asks first if parts were typed. The
// metadata and values follow the server contract (`kind: COMPOSITE`, `parts`,
// `presentation`) and are read from JSON.
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/fixtures.dart';
import '../../../../../support/fixtures_composite.dart';

typedef Change = ({Object? value, bool commit});

/// The field between two text fields, as in a form; the value follows the
/// changes. The field sits inside a `Focus` that counts the Del keys it lets
/// pass, standing for a container such as a row of `DsFieldRows`, which deletes
/// itself on Del.
class _Host extends StatefulWidget {
  const _Host({
    super.key,
    required this.meta,
    required this.value,
    required this.changes,
    required this.readOnly,
    required this.passedDeletes,
  });

  final FieldMeta meta;
  final Object? value;
  final List<Change> changes;
  final bool readOnly;
  final List<int> passedDeletes;

  @override
  State<_Host> createState() => _HostState();
}

class _HostState extends State<_Host> {
  late Object? _value = widget.value;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Focus(
      canRequestFocus: false,
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent ||
            event.logicalKey != LogicalKeyboardKey.delete) {
          return KeyEventResult.ignored;
        }
        widget.passedDeletes.add(1);
        return KeyEventResult.handled;
      },
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          children: [
            const TextField(key: Key('before')),
            SizedBox(
              width: 600,
              child: FieldEditor(
                meta: widget.meta,
                value: _value,
                readOnly: widget.readOnly,
                onChanged: (v, _, {required commit}) {
                  widget.changes.add((value: v, commit: commit));
                  setState(() => _value = v);
                },
              ),
            ),
            const TextField(key: Key('after')),
          ],
        ),
      ),
    ),
  );
}

class _Screen {
  _Screen(this.tester, this.changes, this.passedDeletes);

  final WidgetTester tester;
  final List<Change> changes;

  /// The Del keys the field passed on to its container.
  final List<int> passedDeletes;

  ScreenHarness get screen => ScreenHarness(tester);
  FieldHarness get field => screen.field('address');
  DsCompositeFieldHarness get composite =>
      field.first(DsCompositeFieldHarness.kind);
  TextFieldHarness get after =>
      screen.byKey(TextFieldHarness.kind, const Key('after'));
}

Future<_Screen> _pump(
  WidgetTester tester, {
  Object? value,
  FieldMeta? meta,
  bool readOnly = false,
}) async {
  await initializeDateFormatting('uk_UA');
  final changes = <Change>[];
  final passedDeletes = <int>[];
  await tester.pumpWidget(
    ProviderScope(
      overrides: [rpcProvider.overrideWithValue(standardRpc())],
      child: MaterialApp(
        home: _Host(
          key: UniqueKey(),
          meta: meta ?? addressField,
          value: value,
          changes: changes,
          readOnly: readOnly,
          passedDeletes: passedDeletes,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return _Screen(tester, changes, passedDeletes);
}

void main() {
  test('the contract of the server: COMPOSITE with its parts', () {
    expect(addressField.kind, FieldKind.composite);
    expect(addressField.semantic, FieldSemantic.address);
    expect(
      [for (final p in addressField.parts) p.name],
      ['postalCode', 'region', 'locality', 'street', 'building', 'premises'],
    );
    final again = FieldMeta.fromJson(addressField.toJson());
    expect(again.parts.length, addressField.parts.length);
    expect(again.kind, FieldKind.composite);
  });

  group('what the field shows', () {
    testWidgets('no value: an empty line; a required one is marked', (
      tester,
    ) async {
      for (final empty in <Object?>[null, '', <String, Object?>{}]) {
        final s = await _pump(tester, value: empty);
        expect(s.field.text, '');
        expect(s.composite.text, '');
        expect(s.composite.buttons.map((b) => b.tooltip), ['Заповнити (F4)']);
      }
      final s = await _pump(tester, meta: requiredAddressField);
      expect(s.field.label, 'Адреса *');
    });

    testWidgets('the presentation the server wrote the value as', (
      tester,
    ) async {
      final s = await _pump(tester, value: writtenAddress);
      expect(s.field.text, writtenAddressText);
      expect(s.composite.buttons.map((b) => b.tooltip), [
        'Очистити (Shift+F4)',
        'Заповнити (F4)',
      ]);
    });

    testWidgets('an old value of one line of text, as it is', (tester) async {
      final s = await _pump(tester, value: oldAddressLine);
      expect(s.field.text, oldAddressLine);
    });

    testWidgets('the identifier of the field in the semantics tree', (
      tester,
    ) async {
      final s = await _pump(tester, value: writtenAddress);
      expect(s.screen.semanticsIds, contains('field:address'));
      expect(s.screen.semanticsTextOf('field:address'), contains('Адреса'));
    });
  });

  group('the dialog of the parts', () {
    testWidgets('F4 opens the parts filled with the value; Ctrl+Enter '
        'applies them — the object of the parts without the presentation; '
        'the field shows them and the focus goes on', (tester) async {
      final s = await _pump(tester, value: writtenAddress);
      await s.composite.openParts();
      final dialog = s.composite.partsDialog;
      expect(dialog.isVisible, isTrue);
      expect(dialog.title, 'Адреса');
      expect(dialog.saveButton.text, contains('Застосувати'));
      expect(dialog.form.field('postalCode').text, '01001');
      expect(dialog.form.field('street').text, 'вул. Хрещатик');
      // The first part has the focus.
      expect(s.screen.focusedFieldName, 'postalCode');
      expect(s.screen.semanticsIds, contains('dialog:composite-address'));

      await dialog.form.field('building').enterText('22');
      await dialog.form.field('premises').enterText('5');
      await s.screen.keys.submit();

      expect(dialog.exists, isFalse);
      expect(s.changes.single.commit, isTrue);
      expect(s.changes.single.value, {
        'postalCode': '01001',
        'region': 'м. Київ',
        'locality': 'Київ',
        'street': 'вул. Хрещатик',
        'building': '22',
        'premises': '5',
      });
      // Not written yet: the parts in their order, not the old presentation.
      expect(s.field.text, '01001, м. Київ, Київ, вул. Хрещатик, 22, 5');
      expect(s.after.hasFocus, isTrue);
    });

    testWidgets('Enter goes from part to part, from the last one to '
        '«Застосувати»; Enter on it applies', (tester) async {
      final s = await _pump(tester);
      await s.composite.focus();
      await s.screen.keys.enter();
      final dialog = s.composite.partsDialog;
      expect(dialog.isVisible, isTrue);
      await s.screen.keys.typeText('01001');
      // Enter of a text field is its input action in a test
      for (final p in addressField.parts) {
        expect(s.screen.focusedFieldName, p.name);
        await dialog.form.field(p.name).commit();
      }
      expect(dialog.saveButton.hasFocus, isTrue);
      await s.screen.keys.enter();
      expect(dialog.exists, isFalse);
      expect(s.changes.single.value, {'postalCode': '01001'});
      expect(s.field.text, '01001');
    });

    testWidgets('Space, Alt+↓, a click and «…» open it too', (tester) async {
      final s = await _pump(tester, value: writtenAddress);
      final dialog = s.composite.partsDialog;

      await s.composite.focus();
      await s.screen.keys.space();
      expect(dialog.isVisible, isTrue);
      await s.screen.keys.escape();
      expect(dialog.exists, isFalse);

      await s.screen.keys.openList();
      expect(dialog.isVisible, isTrue);
      await s.screen.keys.escape();

      await s.composite.first(DsFieldTextHarness.kind).tap();
      expect(dialog.isVisible, isTrue);
      await s.screen.keys.escape();

      await s.composite.openButton.tap();
      expect(dialog.isVisible, isTrue);
      await s.screen.keys.escape();
      expect(s.changes, isEmpty);
    });

    testWidgets('Esc without changes closes at once: the value and the '
        'focus stay', (tester) async {
      final s = await _pump(tester, value: writtenAddress);
      await s.composite.openParts();
      await s.screen.keys.escape();
      expect(s.composite.partsDialog.exists, isFalse);
      expect(s.changes, isEmpty);
      expect(s.field.text, writtenAddressText);
      expect(s.composite.hasFocus, isTrue);
    });

    testWidgets('Esc with a typed part asks; «Закрити без запису» keeps '
        'the value', (tester) async {
      final s = await _pump(tester, value: writtenAddress);
      await s.composite.openParts();
      final dialog = s.composite.partsDialog;
      await dialog.form.field('premises').enterText('7');
      await s.screen.keys.escape();
      final question = dialog.unsavedQuestion;
      expect(question.isVisible, isTrue);
      await question.discard();
      expect(dialog.exists, isFalse);
      expect(s.changes, isEmpty);
      expect(s.field.text, writtenAddressText);
      expect(s.composite.hasFocus, isTrue);
    });

    testWidgets('applied without a change: the value and its presentation '
        'stay', (tester) async {
      final s = await _pump(tester, value: writtenAddress);
      await s.composite.openParts();
      await s.screen.keys.submit();
      expect(s.composite.partsDialog.exists, isFalse);
      expect(s.changes, isEmpty);
      expect(s.field.text, writtenAddressText);
      expect(s.after.hasFocus, isTrue);
    });

    testWidgets('every part cleared: no value', (tester) async {
      final s = await _pump(
        tester,
        value: {'postalCode': '01001', 'presentation': '01001'},
      );
      await s.composite.openParts();
      await s.composite.partsDialog.form.field('postalCode').enterText('');
      await s.screen.keys.submit();
      expect(s.changes.single, (value: null, commit: true));
      expect(s.field.text, '');
    });
  });

  group('an old line of text', () {
    testWidgets('the dialog shows the line and empty parts; applied '
        'without a part, the line stays', (tester) async {
      final s = await _pump(tester, value: oldAddressLine);
      await s.composite.openParts();
      final dialog = s.composite.partsDialog;
      expect(dialog, showsTextContaining('«$oldAddressLine»'));
      expect(dialog.form.field('street').text, '');
      await s.screen.keys.submit();
      expect(s.changes, isEmpty);
      expect(s.field.text, oldAddressLine);
    });

    testWidgets('the old line kept in the object (`text` of M0) is the '
        'same', (tester) async {
      final s = await _pump(tester, value: {'text': oldAddressLine});
      expect(s.field.text, oldAddressLine);
      await s.composite.openParts();
      final dialog = s.composite.partsDialog;
      expect(dialog, showsTextContaining('«$oldAddressLine»'));
      await s.screen.keys.submit();
      expect(s.changes, isEmpty);
      await s.composite.clear();
      expect(s.changes.single, (value: null, commit: true));
    });

    testWidgets('a filled part replaces the line with the parts', (
      tester,
    ) async {
      final s = await _pump(tester, value: oldAddressLine);
      await s.composite.openParts();
      final dialog = s.composite.partsDialog;
      await dialog.form.field('locality').enterText('Київ');
      await dialog.form.field('street').enterText('вул. Хрещатик');
      await dialog.form.field('building').enterText('1');
      await s.screen.keys.submit();
      expect(s.changes.single.value, {
        'locality': 'Київ',
        'street': 'вул. Хрещатик',
        'building': '1',
      });
      expect(s.field.text, 'Київ, вул. Хрещатик, 1');
    });
  });

  // A nonresident's address is typed, so a key must not open the dialog and
  // send the letters into «Країна». The server accepts an address as a line or
  // as parts and keeps a line as typed; the field does not depend on the kind
  // of the card.
  group('a line typed in the field', () {
    testWidgets('a typed character starts the line; Enter gives the string '
        'to the form and goes on', (tester) async {
      final s = await _pump(tester);
      await s.composite.typeLine('Berlin, Hauptstraße 1');
      expect(s.composite.lineBox.text, 'Berlin, Hauptstraße 1');
      expect(s.changes, isEmpty);
      await s.screen.keys.enter();
      expect(s.composite.lineBox.exists, isFalse);
      expect(s.changes.single, (value: 'Berlin, Hauptstraße 1', commit: true));
      expect(s.field.text, 'Berlin, Hauptstraße 1');
      expect(s.after.hasFocus, isTrue);
      expect(s.composite.partsDialog.exists, isFalse);
    });

    testWidgets('the first character stays on the desktop and the web, '
        'where a text box selects all on its focus', (tester) async {
      final s = await _pump(tester);
      await s.composite.typeLine('Warszawa');
      expect(s.composite.lineBox.text, 'Warszawa');
      await s.screen.keys.enter();
      expect(s.changes.single.value, 'Warszawa');
    }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

    testWidgets('Esc puts the value back and keeps the focus', (tester) async {
      final s = await _pump(tester, value: writtenAddress);
      await s.composite.typeLine('Paris');
      await s.screen.keys.escape();
      expect(s.composite.lineBox.exists, isFalse);
      expect(s.changes, isEmpty);
      expect(s.field.text, writtenAddressText);
      expect(s.composite.hasFocus, isTrue);
    });

    testWidgets('F2 corrects the line the field shows; the same text '
        'changes nothing', (tester) async {
      var s = await _pump(tester, value: oldAddressLine);
      await s.composite.focus();
      await s.screen.keys.edit();
      expect(s.composite.lineBox.text, oldAddressLine);
      await s.screen.keys.typeAtCaret(', оф. 2');
      await s.screen.keys.enter();
      expect(s.changes.single.value, '$oldAddressLine, оф. 2');

      s = await _pump(tester, value: writtenAddress);
      await s.composite.focus();
      await s.screen.keys.edit();
      expect(s.composite.lineBox.text, writtenAddressText);
      await s.screen.keys.enter();
      expect(s.changes, isEmpty);
      expect(s.composite.value, writtenAddress);
    });

    testWidgets('leaving the field gives the line, as a text field gives '
        'its text', (tester) async {
      final s = await _pump(tester);
      await s.composite.typeLine('Warszawa, ul. Prosta 1');
      await s.after.focus();
      expect(s.changes.single.value, 'Warszawa, ul. Prosta 1');
      expect(s.field.text, 'Warszawa, ul. Prosta 1');
      expect(s.after.hasFocus, isTrue);
    });

    testWidgets('a blank line clears the field', (tester) async {
      final s = await _pump(tester, value: writtenAddress);
      await s.composite.focus();
      await s.screen.keys.edit();
      await s.composite.lineBox.enterText('  ');
      await s.screen.keys.enter();
      expect(s.changes.single, (value: null, commit: true));
      expect(s.field.text, '');
    });

    testWidgets('F4 gives the line and opens the parts over it', (
      tester,
    ) async {
      final s = await _pump(tester);
      await s.composite.typeLine('Vilnius');
      await s.screen.keys.openPicker();
      expect(s.changes.single.value, 'Vilnius');
      final dialog = s.composite.partsDialog;
      expect(dialog.isVisible, isTrue);
      expect(dialog, showsTextContaining('«Vilnius»'));
    });

    testWidgets('Space still opens the parts; a read-only field takes no '
        'typing', (tester) async {
      var s = await _pump(tester);
      await s.composite.focus();
      await s.screen.keys.space();
      expect(s.composite.partsDialog.isVisible, isTrue);
      expect(s.composite.lineBox.exists, isFalse);
      await s.screen.keys.escape();

      s = await _pump(tester, value: writtenAddress, readOnly: true);
      await s.composite.focus();
      await s.screen.typeKeys('A');
      await s.screen.keys.edit();
      expect(s.composite.lineBox.exists, isFalse);
      expect(s.changes, isEmpty);
    });
  });

  group('clearing', () {
    testWidgets('Shift+F4, Delete and «Очистити» clear the field', (
      tester,
    ) async {
      var s = await _pump(tester, value: writtenAddress);
      await s.composite.clear();
      expect(s.changes.single, (value: null, commit: true));
      expect(s.field.text, '');

      s = await _pump(tester, value: oldAddressLine);
      await s.composite.focus();
      await s.screen.keys.deleteRow();
      expect(s.changes.single, (value: null, commit: true));

      s = await _pump(tester, value: writtenAddress);
      await s.composite.clearButton.tap();
      expect(s.changes.single, (value: null, commit: true));
    });

    testWidgets('an empty field has nothing to clear', (tester) async {
      final s = await _pump(tester);
      await s.composite.clear();
      expect(s.changes, isEmpty);
    });

    testWidgets('Del clears a filled field and stops there; from '
        'an empty one it passes to what holds the field (a row of '
        '`DsFieldRows` deletes itself, keyboard.md §3)', (tester) async {
      var s = await _pump(tester, value: writtenAddress);
      await s.composite.focus();
      await s.screen.keys.deleteRow();
      expect(s.changes.single, (value: null, commit: true));
      expect(s.passedDeletes, isEmpty);

      s = await _pump(tester);
      await s.composite.focus();
      await s.screen.keys.deleteRow();
      expect(s.changes, isEmpty);
      expect(s.passedDeletes, [1]);
    });
  });

  group('read-only', () {
    testWidgets('Enter goes on; Shift+F4 and Delete change nothing', (
      tester,
    ) async {
      final s = await _pump(tester, value: writtenAddress, readOnly: true);
      expect(s.composite.isReadOnly, isTrue);
      expect(s.composite.buttons.map((b) => b.tooltip), ['Переглянути (F4)']);
      await s.composite.clear();
      await s.screen.keys.deleteRow();
      expect(s.changes, isEmpty);
      await s.screen.keys.enter();
      expect(s.composite.viewDialog.exists, isFalse);
      expect(s.after.hasFocus, isTrue);
    });

    testWidgets('F4 shows the parts for reading; Esc closes', (tester) async {
      final s = await _pump(tester, value: writtenAddress, readOnly: true);
      await s.composite.openParts();
      final view = s.composite.viewDialog;
      expect(view.isVisible, isTrue);
      expect(view.title, 'Адреса');
      expect(s.composite.viewPart('Вулиця').text, 'вул. Хрещатик');
      expect(s.composite.viewPart('Будинок').text, '1');
      expect(view.dismissButton.text, 'Закрити');
      await s.screen.keys.escape();
      expect(view.exists, isFalse);
      expect(s.changes, isEmpty);
      expect(s.composite.hasFocus, isTrue);
    });

    testWidgets('an old line shows as it is in the view too', (tester) async {
      final s = await _pump(tester, value: oldAddressLine, readOnly: true);
      await s.composite.openParts();
      expect(s.composite.viewDialog, showsTextContaining('«$oldAddressLine»'));
    });
  });
}
