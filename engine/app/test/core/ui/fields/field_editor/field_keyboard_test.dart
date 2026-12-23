// Tests the keys of the generic form fields:
// * a choice from a list (enum): a letter picks the option, F4 / Alt+↓ / Space
//   open the list, Enter takes the option under the cursor immediately (no
//   arrow key needed first), letters move the cursor in the open list, Esc
//   keeps the value; Enter on a filled field moves to the next field;
// * a read-only reference: Enter moves on, F4 / Ctrl+Shift+F4 open the item;
// * a check box: Space toggles, Enter moves on.
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/ui/catalog_card.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import 'field_editor_harness.dart';

typedef Change = ({Object? value, bool commit});

const _kind = FieldMeta(
  name: 'kind',
  label: 'Вид',
  kind: FieldKind.enum_,
  enumValues: [
    EnumValue(value: 'LEGAL', label: 'Юридична особа'),
    EnumValue(value: 'FOP', label: 'ФОП'),
    EnumValue(value: 'PERSON', label: 'Фізична особа'),
    EnumValue(value: 'NONRESIDENT', label: 'Нерезидент'),
    EnumValue(value: 'farm', label: 'Фермерське господарство'),
  ],
);

final _desktop = TargetPlatformVariant({
  TargetPlatform.linux,
  TargetPlatform.windows,
});

/// One field between two text fields; the field has the focus. The value
/// follows the changes, as in a form.
class _Host extends StatefulWidget {
  const _Host({
    super.key,
    required this.meta,
    required this.value,
    required this.changes,
    required this.focus,
    this.readOnly = false,
    this.ownFocus = false,
    this.repr,
  });

  final FieldMeta meta;
  final Object? value;
  final String? repr;
  final List<Change> changes;
  final FocusNode focus;
  final bool readOnly;

  /// Whether the editor creates its own focus node, like the header fields of a
  /// form.
  final bool ownFocus;

  @override
  State<_Host> createState() => _HostState();
}

class _HostState extends State<_Host> {
  late Object? _value = widget.value;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        children: [
          const TextField(key: Key('before')),
          SizedBox(
            width: 300,
            child: FieldEditor(
              meta: widget.meta,
              value: _value,
              repr: widget.repr,
              readOnly: widget.readOnly,
              focusNode: widget.ownFocus ? null : widget.focus,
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
  );
}

final _opened = <CatalogCardRequest>[];

/// Documents opened by the fields ([documentOpenerProvider]).
final _openedDocs = <String>[];

/// The host with [meta] in it, with the focus on the field (through `focus`, or
/// by Tab from «before» for an editor with its own focus node).
Future<(List<Change>, FocusNode, FieldHostHarness)> _pump(
  WidgetTester tester,
  FieldMeta meta, {
  Object? value,
  String? repr,
  bool readOnly = false,
  bool ownFocus = false,
}) async {
  await initializeDateFormatting('uk_UA');
  _opened.clear();
  _openedDocs.clear();
  final changes = <Change>[];
  final focus = FocusNode(debugLabel: 'field');
  addTearDown(focus.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(standardRpc()),
        catalogCardOpenerProvider.overrideWithValue((context, request) async {
          _opened.add(request);
          return null;
        }),
        documentOpenerProvider.overrideWithValue((context, id) async {
          _openedDocs.add(id);
        }),
      ],
      child: MaterialApp(
        home: _Host(
          key: UniqueKey(),
          meta: meta,
          value: value,
          repr: repr,
          readOnly: readOnly,
          changes: changes,
          focus: focus,
          ownFocus: ownFocus,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  final host = FieldHostHarness(tester);
  if (ownFocus) {
    // Tab from the field before.
    await host.before.focus();
    await host.keys.tab();
  } else {
    focus.requestFocus();
    await tester.pump();
  }
  return (changes, focus, host);
}

void main() {
  group('choice from a list', () {
    testWidgets('Enter in the open list takes the current value at once '
        'and goes to the next field', (tester) async {
      final (changes, focus, host) = await _pump(tester, _kind, value: 'FOP');
      final list = host.editor.dropdown;
      await host.keys.openPicker();
      expect(list.isOpen, isTrue);
      await host.keys.enter();
      expect(list.isOpen, isFalse);
      expect(changes.last, (value: 'FOP', commit: true));
      expect(focus.hasPrimaryFocus, isFalse);
      expect(host.after.hasFocus, isTrue);
    }, variant: _desktop);

    testWidgets('F4, Alt+↓ and Space open the list; Esc keeps the value', (
      tester,
    ) async {
      final (changes, focus, host) = await _pump(tester, _kind, value: 'FOP');
      final list = host.editor.dropdown;
      await host.keys.openPicker();
      expect(list.isOpen, isTrue);
      await host.keys.arrowDown();
      await host.keys.escape();
      expect(list.isOpen, isFalse);
      expect(changes, isEmpty);
      expect(focus.hasPrimaryFocus, isTrue);

      await host.keys.openList();
      expect(list.isOpen, isTrue);
      await host.keys.escape();
      await host.keys.space();
      expect(list.isOpen, isTrue);
      await host.keys.arrowDown();
      await host.keys.enter();
      expect(changes.last, (value: 'PERSON', commit: true));
      expect(host, showsText('Фізична особа'));
      expect(host.editor.text, 'Фізична особа');
    });

    testWidgets('typing in the open list moves the cursor; Enter takes it', (
      tester,
    ) async {
      final (changes, _, host) = await _pump(tester, _kind, value: 'LEGAL');
      await host.keys.openPicker();
      await host.keys.pressCharacter(LogicalKeyboardKey.keyN, 'н');
      // Nothing is chosen until Enter.
      expect(changes, isEmpty);
      await host.keys.enter();
      expect(changes.last, (value: 'NONRESIDENT', commit: true));
    });

    testWidgets('a letter on the closed field picks the variant; repeated, '
        'the next one with it', (tester) async {
      final (changes, _, host) = await _pump(tester, _kind, value: 'LEGAL');
      await host.keys.pressCharacter(LogicalKeyboardKey.keyA, 'ф');
      expect(changes.last, (value: 'FOP', commit: true));
      expect(host, showsText('ФОП'));
      expect(host.editor.text, 'ФОП');
      await host.keys.pressCharacter(LogicalKeyboardKey.keyA, 'ф');
      expect(changes.last, (value: 'PERSON', commit: true));
      await host.keys.pressCharacter(LogicalKeyboardKey.keyA, 'ф');
      expect(changes.last, (value: 'farm', commit: true));
      expect(host.editor.dropdown.isOpen, isFalse);
    });

    testWidgets('Enter on a filled field goes to the next field; on an '
        'empty one it opens the list — unless the field may stay empty '
        '(keyboard-faults §4: «Відсоток оплати» took two Enter)', (
      tester,
    ) async {
      var (changes, _, host) = await _pump(tester, _kind, value: 'FOP');
      await host.keys.enter();
      expect(host.editor.dropdown.isOpen, isFalse);
      expect(host.after.hasFocus, isTrue);
      expect(changes, isEmpty);

      // When not required («—» is among the options), one Enter moves on and
      // the value stays empty.
      (changes, _, host) = await _pump(tester, _kind);
      await host.keys.enter();
      expect(host.editor.dropdown.isOpen, isFalse);
      expect(host.after.hasFocus, isTrue);
      expect(changes, isEmpty);

      // When required, Enter opens the list, and the next Enter takes the
      // option under the cursor and moves on.
      const required = FieldMeta(
        name: 'kind',
        label: 'Вид',
        kind: FieldKind.enum_,
        required: true,
        enumValues: [
          EnumValue(value: 'LEGAL', label: 'Юридична особа'),
          EnumValue(value: 'FOP', label: 'ФОП'),
        ],
      );
      (changes, _, host) = await _pump(tester, required);
      await host.keys.enter();
      expect(host.editor.dropdown.isOpen, isTrue);
      await host.keys.enter();
      expect(changes.last, (value: 'LEGAL', commit: true));
      expect(host.after.hasFocus, isTrue);
    }, variant: _desktop);

    testWidgets(
      'F4 ↓ Enter chooses and goes on: the digits typed right after it go into the next field',
      (tester) async {
        final (changes, _, host) = await _pump(
          tester,
          _kind,
          value: 'LEGAL',
          ownFocus: true,
        );
        await host.keys.openPicker();
        expect(host.editor.dropdown.isOpen, isTrue);
        await host.keys.arrowDown();
        await host.keys.enter();
        expect(changes.last, (value: 'FOP', commit: true));
        expect(host.editor.dropdown.isOpen, isFalse);
        expect(host.after.hasFocus, isTrue);
        // The keys of the date reach the next field, while its text comes from
        // the input method.
        await host.keys.typeKeys('27');
        await host.keys.typeText('27.04.2026');
        expect(host.after.text, '27.04.2026');
        expect(changes, hasLength(1));
      },
    );

    testWidgets('Space in the open list takes the variant and keeps the '
        'field', (tester) async {
      final (changes, focus, host) = await _pump(tester, _kind, value: 'LEGAL');
      await host.keys.openPicker();
      await host.keys.arrowDown();
      await host.keys.space();
      expect(changes.last, (value: 'FOP', commit: true));
      expect(host.editor.dropdown.isOpen, isFalse);
      expect(focus.hasPrimaryFocus, isTrue);
      await host.keys.pressCharacter(LogicalKeyboardKey.keyA, 'ф');
      expect(changes.last, (value: 'PERSON', commit: true));
      await host.keys.enter();
      expect(host.after.hasFocus, isTrue);
    });

    // «Виплата дивідендів» comes after «Виплата заробітної плати», so a space
    // typed among the letters must not open the list (closed field) or take the
    // option (open list): the second word is typed, as in a `<select>`.
    testWidgets('a space among the letters typed continues the search, on '
        'the closed field and in the open list', (tester) async {
      const operation = FieldMeta(
        name: 'operation',
        label: 'Вид операції',
        kind: FieldKind.enum_,
        enumValues: [
          EnumValue(value: 'SUPPLIER_PAYMENT', label: 'Оплата постачальнику'),
          EnumValue(value: 'SALARY_PAYMENT', label: 'Виплата заробітної плати'),
          EnumValue(value: 'DIVIDEND_PAYMENT', label: 'Виплата дивідендів'),
        ],
      );
      Future<void> type(HarnessKeyboard keys, String text) async {
        for (final ch in text.split('')) {
          await keys.pressCharacter(
            ch == ' ' ? LogicalKeyboardKey.space : LogicalKeyboardKey.keyA,
            ch,
          );
        }
      }

      var (changes, _, host) = await _pump(
        tester,
        operation,
        value: 'SUPPLIER_PAYMENT',
      );
      await type(host.keys, 'виплата д');
      expect(host.editor.dropdown.isOpen, isFalse);
      expect(changes.last, (value: 'DIVIDEND_PAYMENT', commit: true));

      (changes, _, host) = await _pump(
        tester,
        operation,
        value: 'SUPPLIER_PAYMENT',
      );
      await host.keys.openPicker();
      await type(host.keys, 'виплата д');
      expect(host.editor.dropdown.isOpen, isTrue);
      expect(changes, isEmpty);
      await host.keys.enter();
      expect(changes.last, (value: 'DIVIDEND_PAYMENT', commit: true));
    });

    testWidgets('Tab in the open list takes the variant and goes on', (
      tester,
    ) async {
      final (changes, _, host) = await _pump(tester, _kind, value: 'LEGAL');
      await host.keys.openPicker();
      await host.keys.arrowDown();
      await host.keys.tab();
      expect(host.editor.dropdown.isOpen, isFalse);
      expect(changes.last, (value: 'FOP', commit: true));
      expect(host.after.hasFocus, isTrue);
    });

    testWidgets('a click opens the list, a click on a variant takes it', (
      tester,
    ) async {
      final (changes, _, host) = await _pump(tester, _kind, value: 'LEGAL');
      final list = host.editor.dropdown;
      await list.open();
      expect(list.isOpen, isTrue);
      await list.choose('Нерезидент');
      expect(list.isOpen, isFalse);
      expect(changes.last, (value: 'NONRESIDENT', commit: true));
    });
  });

  group('read-only reference', () {
    const meta = FieldMeta(
      name: 'counterparty',
      label: 'Контрагент',
      kind: FieldKind.ref,
      refType: 'counterparty',
    );

    testWidgets('Enter goes to the next field', (tester) async {
      final (_, _, host) = await _pump(
        tester,
        meta,
        value: alphaId,
        repr: 'ТОВ «Альфа»',
        readOnly: true,
      );
      await host.keys.enter();
      expect(host.after.hasFocus, isTrue);
    });

    testWidgets('F4 and Ctrl+Shift+F4 open the chosen item', (tester) async {
      final (changes, _, host) = await _pump(
        tester,
        meta,
        value: alphaId,
        repr: 'ТОВ «Альфа»',
        readOnly: true,
      );
      await host.keys.openPicker();
      expect(_opened.single.id, alphaId);
      expect(host, hidesText('Вибір: Контрагенти'));
      await host.keys.openItem();
      expect(_opened, hasLength(2));
      expect(changes, isEmpty);
    });

    // «Документ першої події» of a tax invoice, a read-only reference to a
    // document, must open too: an opener that knows only catalog items opens
    // nothing.
    for (final readOnly in [true, false]) {
      testWidgets('a chosen document opens in its form '
          '(${readOnly ? 'read-only' : 'editable'})', (tester) async {
        const doc = FieldMeta(
          name: 'firstEventDoc',
          label: 'Документ першої події',
          kind: FieldKind.ref,
          refType: 'cash.receipt',
          refKind: FieldMeta.documentRefKind,
        );
        final (changes, _, host) = await _pump(
          tester,
          doc,
          value: invoiceId,
          repr: 'Надходження на банківський рахунок НБ-000001 від 01.10.2026',
          readOnly: readOnly,
        );
        await host.keys.openItem();
        expect(_openedDocs, [invoiceId], reason: 'Ctrl+Shift+F4');
        expect(_opened, isEmpty, reason: 'not a catalog card');
        if (readOnly) {
          await host.keys.openPicker();
          expect(_openedDocs, [invoiceId, invoiceId], reason: 'F4');
        }
        expect(changes, isEmpty);
      });
    }
  });

  group('check box', () {
    const meta = FieldMeta(
      name: 'vatPayer',
      label: 'Платник ПДВ',
      kind: FieldKind.bool_,
    );

    testWidgets('Space toggles, Enter goes on without toggling', (
      tester,
    ) async {
      final (changes, _, host) = await _pump(tester, meta, value: false);
      // The box is the next stop after «before».
      await host.before.focus();
      await host.keys.tab();
      expect(host.editor.checkboxTile.hasFocus, isTrue);
      await host.keys.space();
      expect(changes.single, (value: true, commit: true));
      await host.keys.enter();
      expect(changes, hasLength(1));
      expect(host.after.hasFocus, isTrue);
    }, variant: _desktop);
  });
}
