import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../pickers/pickers_harness.dart';
import 'field_editor_harness.dart';

typedef Change = ({Object? value, String? repr, bool commit});

const _periodMeta = FieldMeta(
  name: 'period',
  label: 'Період',
  kind: FieldKind.period,
);

/// A field for a new password that is typed once ([RevealedPasswords]).
Widget _revealed(bool revealed, Widget field) =>
    revealed ? RevealedPasswords(child: field) : field;

/// Hosts one editor plus a second focusable field (`other`) to move focus
/// to.
Future<(List<Change>, FieldHostHarness)> _pump(
  WidgetTester tester,
  FieldMeta meta, {
  Object? value,
  String? repr,
  ThemeData? theme,
  List<String>? options,
  Map<String, String>? disabledOptions,
  bool readOnly = false,
  String? stateHint,
  FakeRpc? rpc,
  Period? period,
  bool autofocus = false,
  bool revealed = false,
}) async {
  await initializeDateFormatting('uk_UA');
  final changes = <Change>[];
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(rpc ?? standardRpc()),
        // The working period chosen in the top bar.
        if (period != null)
          workingPeriodProvider.overrideWith(() => _FixedPeriod(period)),
      ],
      child: MaterialApp(
        theme: theme,
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        supportedLocales: const [Locale('uk', 'UA')],
        locale: const Locale('uk', 'UA'),
        home: Scaffold(
          body: Column(
            children: [
              SizedBox(
                width: 400,
                child: _revealed(
                  revealed,
                  FieldEditor(
                    meta: meta,
                    value: value,
                    repr: repr,
                    options: options,
                    disabledOptions: disabledOptions,
                    readOnly: readOnly,
                    stateHint: stateHint,
                    autofocus: autofocus,
                    onChanged: (v, r, {required commit}) =>
                        changes.add((value: v, repr: r, commit: commit)),
                  ),
                ),
              ),
              const TextField(key: Key('other')),
            ],
          ),
        ),
      ),
    ),
  );
  return (changes, FieldHostHarness(tester));
}

/// A working period set by the test.
class _FixedPeriod extends WorkingPeriodNotifier {
  _FixedPeriod(this.period);

  final Period period;

  @override
  Period build() => period;
}

void main() {
  // `fieldStates.<field>.hint` of the server: why a field is read-only.
  testWidgets('the reason of the state shows under every kind of field', (
    tester,
  ) async {
    const hint = 'Змінюється документом «Податковий статус»';
    for (final meta in const [
      FieldMeta(name: 'code', label: 'Код', kind: FieldKind.string),
      FieldMeta(
        name: 'taxSystem',
        label: 'Система оподаткування',
        kind: FieldKind.enum_,
        enumValues: [EnumValue(value: 'GENERAL', label: 'Загальна')],
      ),
      FieldMeta(name: 'vatPayer', label: 'Платник ПДВ', kind: FieldKind.bool_),
    ]) {
      final (_, host) = await _pump(
        tester,
        meta,
        value: meta.kind == FieldKind.bool_ ? true : 'GENERAL',
        readOnly: true,
        stateHint: hint,
      );
      expect(
        (host.editor.isReadOnly, host.editor.helperText),
        (true, hint),
        reason: meta.name,
      );
    }
    final (_, plain) = await _pump(
      tester,
      const FieldMeta(name: 'code', label: 'Код', kind: FieldKind.string),
    );
    expect(plain.editor.helperText, isNull);
  });

  group('an empty required field', () {
    const name = FieldMeta(
      name: 'name',
      label: 'Найменування',
      kind: FieldKind.string,
      required: true,
    );
    const ref = FieldMeta(
      name: 'counterparty',
      label: 'Контрагент',
      kind: FieldKind.ref,
      refType: 'counterparty',
      required: true,
    );
    final base = AppTheme.of();

    testWidgets('has the border of «virno» until it is filled', (tester) async {
      for (final meta in [name, ref]) {
        final (_, host) = await _pump(tester, meta, theme: base);
        expect(
          host.editor.ownBorderColor,
          DsColors.virno.fieldRequiredEmpty,
          reason: meta.name,
        );
      }
      final (_, filled) = await _pump(
        tester,
        name,
        value: 'ТОВ «Приклад»',
        theme: base,
      );
      expect(filled.editor.ownBorderColor, isNull);
    });

    testWidgets('is not marked when optional or read-only', (tester) async {
      final (_, optional) = await _pump(
        tester,
        const FieldMeta(
          name: 'note',
          label: 'Примітка',
          kind: FieldKind.string,
        ),
        theme: base,
      );
      expect(optional.editor.ownBorderColor, isNull);
      final (_, readOnly) = await _pump(
        tester,
        const FieldMeta(
          name: 'name',
          label: 'Найменування',
          kind: FieldKind.string,
          required: true,
          readOnly: true,
        ),
        theme: base,
      );
      expect(readOnly.editor.ownBorderColor, isNull);
    });

    testWidgets('has the same border in the default theme and in a bare '
        'theme', (tester) async {
      // A test without the app's theme reads the roles of the default
      // «virno» (DsColors.of).
      for (final theme in [AppTheme.of(), null]) {
        final (_, host) = await _pump(tester, name, theme: theme);
        expect(
          host.editor.ownBorderColor,
          DsColors.virno.fieldRequiredEmpty,
          reason: '$theme',
        );
      }
    });
  });

  // Enter commits the field and moves on.
  testWidgets('Enter in an amount commits it and moves to the next field', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'sum', label: 'Сума', kind: FieldKind.amount),
    );
    await host.editor.enterText('125');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '125.00', repr: null, commit: true));
    expect(host.other.hasFocus, isTrue);
  });

  // No typed character may be lost: without «/», «1/4» typed into a number
  // field would become «14».
  testWidgets('a number field takes a common fraction: «1/4» is 0,25; «1/3» '
      'is explained under the field, the text stays', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'share', label: 'Частка', kind: FieldKind.decimal),
    );
    await host.editor.enterText('1/4');
    expect(host.editor.text, '1/4');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '0.25', repr: null, commit: true));

    await host.editor.enterText('1/3');
    expect(host.editor.text, '1/3');
    expect(
      host.editor,
      showsTextContaining('«1/3» не має точного десяткового запису'),
    );
  });

  // «Код за КВЕД (основний)» on the organization card is computed, so it must
  // not just swallow «14.13» typed into it and show nothing.
  testWidgets('a field that cannot be changed says why when a character is '
      'typed into it, and keeps its value', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'kved',
        label: 'Код за КВЕД (основний)',
        kind: FieldKind.string,
        readOnly: true,
        hint:
            'Заповнюється з основного рядка таблиці «Види діяльності», '
            'щойно його обрано',
      ),
      value: '10.71',
      readOnly: true,
    );
    await host.editor.focus();
    // A key, as a user presses it: the field takes no text.
    await host.editor.keys.press(LogicalKeyboardKey.digit1);
    expect(host.editor.text, '10.71');
    expect(changes, isEmpty);
    expect(
      host.editor.screen,
      showsText(
        '«Код за КВЕД (основний)» тут не змінюється: Заповнюється з '
        'основного рядка таблиці «Види діяльності», щойно його обрано',
      ),
    );
  });

  testWidgets('Enter in a date commits it and moves to the next field', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
    );
    await host.editor.enterText('010426');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2026-04-01', repr: null, commit: true));
    expect(host.other.hasFocus, isTrue);
  });

  testWidgets('single-line fields ask the keyboard for «next»', (tester) async {
    final (_, host) = await _pump(
      tester,
      const FieldMeta(name: 'n', label: 'Номер', kind: FieldKind.string),
    );
    expect(host.editor.textInputAction, TextInputAction.next);
  });

  testWidgets('Enter on a filled reference moves on without the picker', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'counterparty',
        label: 'Контрагент',
        kind: FieldKind.ref,
        refType: 'counterparty',
      ),
      value: 'cp-1',
      repr: 'ТОВ «Альфа»',
    );
    await host.editor.tap();
    // A click opens the list under the field; Esc closes it, the field
    // keeps the focus and its value.
    expect(host.hasRefSuggest, isTrue);
    await host.keys.escape();
    expect(host.hasRefSuggest, isFalse);
    expect(host.editor.text, 'ТОВ «Альфа»');
    await host.keys.enter();
    expect(host.dialogCount, 0);
    expect(host.hasRefSuggest, isFalse);
    expect(host.other.hasFocus, isTrue);
    expect(changes, isEmpty);
  });

  testWidgets('Enter on an empty required reference opens the list under '
      'it', (tester) async {
    final (_, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'counterparty',
        label: 'Контрагент',
        kind: FieldKind.ref,
        refType: 'counterparty',
        required: true,
      ),
    );
    await host.editor.focus();
    expect(host.hasRefSuggest, isFalse);
    await host.keys.enter();
    await host.awaitRefSuggest();
    expect(host.dialogCount, 0, reason: 'the list, not the picker');
    expect(host.refSuggest('counterparty').rows, isNotEmpty);
  });

  testWidgets(
    'Enter on an empty reference that is not required goes on at once: no list, nothing picked',
    (tester) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(
          name: 'warehouse',
          label: 'Склад',
          kind: FieldKind.ref,
          refType: 'counterparty',
        ),
      );
      await host.editor.focus();
      await host.keys.enter();
      expect(host.hasRefSuggest, isFalse);
      expect(host.dialogCount, 0);
      expect(changes, isEmpty);
      expect(host.other.hasFocus, isTrue, reason: 'Enter — the next field');
      // Space and Alt+↓ still open the list
      await host.editor.focus();
      await host.keys.space();
      await host.awaitRefSuggest();
      expect(host.refSuggest('warehouse').rows, isNotEmpty);
    },
  );

  testWidgets(
    'Enter, Enter through an empty required reference goes on: nothing is picked, no card opens; ↓ Enter takes the first match',
    (tester) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(
          name: 'counterparty',
          label: 'Контрагент',
          kind: FieldKind.ref,
          refType: 'counterparty',
          required: true,
        ),
      );
      await host.editor.focus();
      await host.keys.enter();
      await host.awaitRefSuggest();
      final list = host.refSuggest('counterparty');
      expect(list.rows, isNotEmpty);
      expect(
        list.cursor,
        -1,
        reason: 'nothing typed: nothing under the cursor',
      );

      await host.keys.enter();
      expect(host.hasRefSuggest, isFalse);
      expect(host.dialogCount, 0, reason: 'no card, no picker');
      expect(changes, isEmpty, reason: 'the first item is not taken');
      expect(host.editor.text, '');
      expect(host.other.hasFocus, isTrue, reason: 'Enter — the next field');

      // Back in the field: ↓ puts the cursor on the first match.
      await host.editor.focus();
      await host.keys.enter();
      await host.awaitRefSuggest();
      await host.keys.arrowDown();
      expect(host.refSuggest('counterparty').cursor, 0);
      await host.keys.enter();
      expect(changes.last.commit, isTrue);
      expect(changes.last.value, isNotNull);
      expect(host.other.hasFocus, isTrue);
    },
  );

  testWidgets(
    'amount: keystrokes are uncommitted, blur commits the wire value',
    (tester) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(name: 'sum', label: 'Сума', kind: FieldKind.amount),
        value: '10.00',
      );
      expect(host.editor.text, '10,00');
      await host.editor.enterText('1 234,5');
      expect(changes.last, (value: '1234.50', repr: null, commit: false));
      await host.other.tap();
      expect(changes.last, (value: '1234.50', repr: null, commit: true));
      // left: grouped, as the form totals
      expect(host.editor.text, Fmt.amount('1234.50'));
      expect(host.editor.text, isNot('1234,50'));
    },
  );

  testWidgets('amount: shown with thousands separators, typed without them', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'sum', label: 'Сума', kind: FieldKind.amount),
      value: '100000.00',
    );
    expect(host.editor.text, Fmt.amount('100000.00'));
    expect(host.editor.text, isNot('100000,00'));
    await host.editor.textField.tap();
    expect(host.editor.text, '100000,00');
    await host.other.tap();
    expect(host.editor.text, Fmt.amount('100000.00'));
    expect(changes, isEmpty, reason: 'only shown, nothing changed');
  });

  testWidgets('a plain number (a year) has no thousands separators', (
    tester,
  ) async {
    final (_, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'year',
        label: 'Рік',
        kind: FieldKind.int_,
        semantic: FieldSemantic.year,
      ),
      value: 2026,
    );
    expect(host.editor.text, '2026');
  });

  testWidgets('amount: invalid text shows an error and is reverted on blur', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'sum', label: 'Сума', kind: FieldKind.amount),
      value: '10.00',
    );
    await host.editor.enterText('12,3,4');
    expect(host.editor.errorText, 'Введіть число');
    expect(changes, isEmpty);
    await host.other.tap();
    expect(host.editor.text, '10,00');
    expect(changes, isEmpty);
  });

  testWidgets('blur without typing does not commit', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'n', label: 'Назва', kind: FieldKind.string),
      value: 'А',
    );
    await host.editor.textField.tap();
    await host.other.tap();
    expect(changes, isEmpty);
  });

  testWidgets('int fields produce JSON integers', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'days', label: 'Днів', kind: FieldKind.int_),
    );
    await host.editor.enterText('30');
    await host.editor.commitWith(TextInputAction.done);
    expect(changes.last, (value: 30, repr: null, commit: true));
  });

  testWidgets('date: typed shorthand becomes ISO and is redisplayed', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-03-15',
    );
    expect(host.editor.text, '15.03.2026');
    await host.editor.enterText('010426');
    await host.editor.commitWith(TextInputAction.done);
    expect(changes.last, (value: '2026-04-01', repr: null, commit: true));
    expect(host.editor.text, '01.04.2026');
  });

  // Ins in a journal opens a new document with the focus in «Дата», filled with
  // today's date. A field that the form focuses itself has its date selected,
  // so typing replaces it, as after Tab; otherwise the typed digits are
  // appended («13.11.20260511»), followed by «Формат дати… Значення не змінено»
  // (no typed digit is lost).
  testWidgets('date: the autofocused date is selected and typing replaces '
      'it', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-11-13',
      autofocus: true,
    );
    await tester.pumpAndSettle();
    expect(host.editor.hasFocus, isTrue);
    expect(
      host.editor.selection,
      const TextSelection(baseOffset: 0, extentOffset: 10),
    );
    await host.keys.typeAtCaret('05112026');
    expect(host.editor.text, '05112026');
    expect(changes.last, (value: '2026-11-05', repr: null, commit: false));
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2026-11-05', repr: null, commit: true));
    expect(host.editor.text, '05.11.2026');
  }, variant: TargetPlatformVariant.all());

  // No typed digit is lost: a prefix of the date being typed is not reported.
  // `22.12.20` and `221220` would be 22.12.2020, and `22.1` 22 January: a form
  // that locks or reloads on such a value interrupts the typing.
  for (final typed in ['22.12.2025', '22122025']) {
    testWidgets('date: typing $typed reports no prefix as a date', (
      tester,
    ) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
        value: '2026-03-15',
      );
      for (var i = 1; i <= typed.length; i++) {
        await host.editor.enterText(typed.substring(0, i));
      }
      expect(changes.map((c) => c.value), everyElement('2025-12-22'));
      expect(host.editor.text, typed);
      await host.editor.commitWith(TextInputAction.next);
      expect(changes.last, (value: '2025-12-22', repr: null, commit: true));
      expect(host.editor.text, '22.12.2025');
    });
  }

  testWidgets('date: short forms still commit on Enter and blur', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-03-15',
    );
    // A two-digit year means 2000 + yy, once the user commits the date.
    await host.editor.enterText('22.12.25');
    expect(changes, isEmpty);
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2025-12-22', repr: null, commit: true));
    // `ДДММ`: the current year; committed by leaving the field.
    await host.editor.enterText('0704');
    expect(changes, hasLength(1));
    await host.other.focus();
    expect(changes, hasLength(2));
    final year = DateTime.now().year;
    expect(changes.last, (value: '$year-04-07', repr: null, commit: true));
    expect(host.editor.text, '07.04.$year');
  });

  // `3112` → 31.12 of the current year and `31` → the 31st of the current
  // month, both by the business date (`system.info.today`), not the year of the
  // date already in the field. A prefix of a valid date is not flagged, so
  // «Формат дати» does not flicker while a date is still being typed; text that
  // no typing can complete is flagged immediately, and an invalid commit says
  // why the old value is back.
  testWidgets('date: format error only for text that cannot become a date', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-03-15',
    );
    for (final typed in ['1', '15', '151', '1511', '15112', '15.11.2']) {
      await host.editor.enterText(typed);
      expect(host, hidesText('Формат дати: ДД.ММ.РРРР'), reason: typed);
    }
    for (final typed in ['32', '15.13', '1513']) {
      await host.editor.enterText(typed);
      expect(host, showsText('Формат дати: ДД.ММ.РРРР'));
      expect(host.editor.errorText, 'Формат дати: ДД.ММ.РРРР');
    }
    // Committing a prefix that is not a date yet keeps the old value and
    // says so.
    await host.editor.enterText('15112');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes, isEmpty);
    expect(host, showsText('15.03.2026'));
    expect(host.editor.text, '15.03.2026');
    expect(
      host,
      showsTextContaining('Формат дати: ДД.ММ.РРРР'),
      reason: 'the snack bar names the format',
    );
  });

  testWidgets('period: format error only for text that cannot become a month', (
    tester,
  ) async {
    final (_, host) = await _pump(tester, _periodMeta, value: '2026-03');
    for (final typed in ['1', '12.', '12.20', '12.202']) {
      await host.editor.enterText(typed);
      expect(host, hidesText('Формат місяця: ММ.РРРР'), reason: typed);
    }
    await host.editor.enterText('13');
    expect(host, showsText('Формат місяця: ММ.РРРР'));
    expect(host.editor.errorText, 'Формат місяця: ММ.РРРР');
  });

  testWidgets('date: short forms complete from today, not the field', (
    tester,
  ) async {
    WorkingPeriodNotifier.now = () => DateTime(2026, 3, 20);
    addTearDown(() => WorkingPeriodNotifier.now = DateTime.now);
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2025-11-15',
    );
    await host.editor.enterText('3112');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2026-12-31', repr: null, commit: true));
    await host.editor.enterText('7');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2026-03-07', repr: null, commit: true));
    await host.editor.enterText('1.4');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2026-04-01', repr: null, commit: true));
  });

  // With the working period «Грудень 2026» on 13.11.2026, `31` is 31.12.2026
  // (the month of the working period, like the working date of BAS), while `т`
  // is still today.
  testWidgets('date: short forms complete from the working period', (
    tester,
  ) async {
    WorkingPeriodNotifier.now = () => DateTime(2026, 11, 13);
    addTearDown(() => WorkingPeriodNotifier.now = DateTime.now);
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-12-01',
      period: Period(2026, 12),
      rpc: standardRpc()
        ..onValue('system.info.get', {
          'version': '0.1.0',
          'dbPath': 'demo.db',
          'modules': const <Object>[],
          'today': '2026-11-13',
        }),
    );
    await host.editor.enterText('31');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2026-12-31', repr: null, commit: true));
    await host.editor.enterText('1501');
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2026-01-15', repr: null, commit: true));
    await host.editor.textField.tap();
    await host.keys.pressCharacter(LogicalKeyboardKey.keyT, 'т');
    expect(changes.last, (value: '2026-11-13', repr: null, commit: true));
  });

  testWidgets(
    'date: a day past the end of the month says so, not «Формат дати»',
    (tester) async {
      WorkingPeriodNotifier.now = () => DateTime(2026, 11, 13);
      addTearDown(() => WorkingPeriodNotifier.now = DateTime.now);
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
        value: '2026-11-02',
        period: Period(2026, 11),
      );
      await host.editor.enterText('31');
      await host.editor.commitWith(TextInputAction.next);
      expect(changes, isEmpty);
      expect(host.editor.text, '02.11.2026');
      expect(host, showsTextContaining('У листопаді 2026 немає 31-го числа'));
    },
  );

  // The form's Ctrl+S / Ctrl+Enter / Ctrl+P act on the value in the field
  // even when the user did not press Enter after a short form.
  for (final (label, key) in [
    ('Ctrl+S', LogicalKeyboardKey.keyS),
    ('Ctrl+Enter', LogicalKeyboardKey.enter),
    ('Ctrl+P', LogicalKeyboardKey.keyP),
  ]) {
    testWidgets('date: $label commits a short form being typed', (
      tester,
    ) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
        value: '2026-03-15',
      );
      await host.editor.enterText('221225');
      expect(changes, isEmpty);
      await host.keys.ctrl(key);
      expect(changes.single, (value: '2025-12-22', repr: null, commit: true));
      expect(host.editor.text, '22.12.2025');
    });
  }

  testWidgets('F4 in a date opens the calendar', (tester) async {
    final (_, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-03-15',
    );
    await host.editor.textField.tap();
    await host.keys.openPicker();
    expect(host.datePicker, showsTextContaining('березень', times: null));
  });

  // The calendar opens with the focus on the field's day: ↓ moves to the same
  // weekday a week later, and Enter takes it and closes the calendar (in the
  // Material picker nothing got the focus).
  testWidgets('the calendar of a date takes the keys: ↓ and Enter', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-03-15',
    );
    await host.editor.textField.tap();
    await host.keys.openPicker();
    await host.keys.arrowDown();
    await host.keys.enter();
    expect(host.screen.datePicker, isNotShown);
    expect(changes.last, (value: '2026-03-22', repr: null, commit: true));
  });

  // `+`, `-` and `т` in a date field.
  testWidgets('+, - and т change the date and commit it', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-03-15',
    );
    await host.editor.textField.tap();
    await host.keys.pressCharacter(LogicalKeyboardKey.numpadAdd, '+');
    expect(changes.last, (value: '2026-03-16', repr: null, commit: true));
    expect(host.editor.text, '16.03.2026');
    await host.keys.sendCharacter(LogicalKeyboardKey.minus, '-');
    await host.keys.sendCharacter(LogicalKeyboardKey.minus, '-');
    await host.pump();
    expect(changes.last, (value: '2026-03-14', repr: null, commit: true));
    expect(host.editor.text, '14.03.2026');
    // т: the business date of the server (system.info.today), not the clock
    await host.keys.pressCharacter(LogicalKeyboardKey.keyT, 'т');
    expect(changes.last, (value: '2026-03-20', repr: null, commit: true));
  });

  testWidgets('- is still a separator while the date is typed', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
    );
    await host.editor.enterText('31');
    final handled = await host.keys.sendCharacter(
      LogicalKeyboardKey.minus,
      '-',
    );
    await host.pump();
    // Not taken by the field: the text input types it (`31-12-2025`).
    expect(handled, isFalse);
    expect(host.editor.textField.text, '31');
    expect(changes.where((c) => c.commit), isEmpty);
  });

  // A code of a catalog item (`codeOf`, the timesheet letter code): F4 and
  // the button open the catalog picker, the item's code is the value.
  testWidgets('codeOf: F4 picks the code of a catalog item', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'code',
        label: 'Код',
        kind: FieldKind.string,
        codeOf: 'counterparty',
      ),
    );
    expect(host, showsTooltip('Вибрати (F4)'));
    expect(host.editor.chooseButton, isShown);
    await host.editor.textField.tap();
    await host.keys.openPicker();
    final picker = host.picker;
    expect(picker.title, 'Вибір: Контрагенти');
    await picker.table.rowWithText('ТОВ «Альфа»').select();
    await picker.chooseButton.tap();
    // The field shows the value the form passes back, as a reference field does
    // (this host keeps its value; what is checked is the change).
    expect(changes.last, (value: 'К-001', repr: null, commit: true));
  });

  // «Країна реєстрації» is a code from the catalog of countries. Typing
  // searches the catalog by name, as in every reference field, and the chosen
  // item's code is the value; otherwise «Ірланд» would stay as text and the
  // save would reject it by its length.
  testWidgets('codeOf: typing opens the list of the catalog under the field, '
      'Enter takes the item and its code is the value', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'country',
        label: 'Країна реєстрації',
        kind: FieldKind.string,
        codeOf: 'counterparty',
      ),
    );
    await host.editor.textField.tap();
    await host.keys.typeText('альф');
    await host.awaitRefSuggest();
    final list = host.refSuggest('country');
    expect(list.rows, ['К-001 ТОВ «Альфа»']);
    expect(list.canCreate, isFalse);
    expect(host.has(PickerDialogHarness.kind), isFalse);
    await host.keys.enter();
    expect(host.hasRefSuggest, isFalse);
    // The field shows the value the form passes back, as a reference field does
    // (this host keeps its value; what is checked is the change).
    expect(changes.last, (value: 'К-001', repr: null, commit: true));
  });

  testWidgets('date picker uses the Ukrainian calendar', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-03-15',
    );
    await host.editor.calendarButton.tap();
    final calendar = host.datePicker;
    expect(calendar, showsTextContaining('березень', times: null));
    await calendar.chooseDay(20);
    await calendar.confirm();
    expect(changes.last, (value: '2026-03-20', repr: null, commit: true));
  });

  testWidgets('bool and enum commit immediately', (tester) async {
    var (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'vat', label: 'Платник ПДВ', kind: FieldKind.bool_),
      value: false,
    );
    await host.editor.toggle();
    expect(changes.last, (value: true, repr: null, commit: true));

    (changes, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'kind',
        label: 'Вид',
        kind: FieldKind.enum_,
        enumValues: [
          EnumValue(value: 'GOODS', label: 'Товар'),
          EnumValue(value: 'SERVICE', label: 'Послуга'),
        ],
      ),
      value: 'GOODS',
    );
    expect(host, showsText('Товар'));
    expect(host.editor.text, 'Товар');
    await host.editor.choose('Послуга');
    expect(changes.last, (value: 'SERVICE', repr: null, commit: true));
  });

  // An absent value of a flag with a default shows the
  // default the server reads for it, and unchecking it is a change to save.
  testWidgets('bool: absent value shows the default, unchecking saves false', (
    tester,
  ) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'hasTransport',
        label: 'Є транспорт',
        kind: FieldKind.bool_,
        defaultValue: true,
      ),
      value: null,
    );
    await host.editor.toggle();
    expect(changes.last, (value: false, repr: null, commit: true));
  });

  // The server offers an organization only the values of its profile
  // (`fieldStates.options`); the saved value stays, and every value has its
  // explanation in the open list.
  testWidgets('enum: offered values only, the current one kept, hints', (
    tester,
  ) async {
    const kinds = FieldMeta(
      name: 'kind',
      label: 'Вид договору',
      kind: FieldKind.enum_,
      required: true,
      enumValues: [
        EnumValue(value: 'SALE', label: 'З покупцем', hint: 'Покупець: 361'),
        EnumValue(value: 'OTHER', label: 'Інший'),
        EnumValue(
          value: 'PROCESSOR',
          label: 'З переробником',
          hint: 'Давальницька сировина: 206',
        ),
      ],
    );
    var (_, host) = await _pump(
      tester,
      kinds,
      value: 'SALE',
      options: const ['SALE', 'OTHER'],
    );
    expect(host.editor.dropdown.options, ['З покупцем', 'Інший']);
    await host.editor.dropdown.open();
    expect(host.editor.dropdown.optionHint, 'Покупець: 361');

    (_, host) = await _pump(
      tester,
      kinds,
      value: 'PROCESSOR',
      options: const ['SALE', 'OTHER'],
    );
    expect(host.editor.text, 'З переробником');
    expect(host.editor.dropdown.options, [
      'З покупцем',
      'Інший',
      'З переробником',
    ]);

    (_, host) = await _pump(tester, kinds, value: 'OTHER');
    expect(host.editor.dropdown.options, hasLength(3));
  });

  // A value that needs a permission the user lacks
  // (`fieldStates.disabledOptions`, such as «Виплата заробітної плати» for the
  // treasurer) stays in the list, disabled, and says why.
  testWidgets('enum: a disabled value is shown with its reason and is not '
      'chosen', (tester) async {
    const ops = FieldMeta(
      name: 'operation',
      label: 'Вид операції',
      kind: FieldKind.enum_,
      required: true,
      enumValues: [
        EnumValue(value: 'TAX_PAYMENT', label: 'Сплата податку'),
        EnumValue(value: 'SALARY_PAYMENT', label: 'Виплата заробітної плати'),
      ],
    );
    const reason =
        'Немає права «Проведення» для документів «Виплата зарплати».';
    final (changes, host) = await _pump(
      tester,
      ops,
      value: 'TAX_PAYMENT',
      options: const ['TAX_PAYMENT'],
      disabledOptions: const {'SALARY_PAYMENT': reason},
    );
    expect(host.editor.dropdown.options, [
      'Сплата податку',
      'Виплата заробітної плати',
    ]);
    await host.editor.dropdown.open();
    expect(
      host.editor.dropdown.optionSemantics.map((o) => o.tooltip),
      contains(reason),
    );
    await host.editor.dropdown.choose('Виплата заробітної плати');
    expect(changes, isEmpty);
    expect(host.editor.text, 'Сплата податку');
  });

  testWidgets(
    'reference: a click and a typed letter open the list, F4 the picker '
    'with the typed text; Shift+F4 clears',
    (tester) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(
          name: 'counterparty',
          label: 'Контрагент',
          kind: FieldKind.ref,
          refType: 'counterparty',
        ),
        value: alphaId,
        repr: 'ТОВ «Альфа»',
      );
      expect(host.editor.text, 'ТОВ «Альфа»');
      await host.editor.tap();
      expect(host.hasRefSuggest, isTrue);
      expect(host.dialogCount, 0);
      await host.keys.escape();
      expect(host.hasRefSuggest, isFalse);

      await host.keys.clear();
      expect(changes.last, (value: null, repr: null, commit: true));

      await host.keys.typeText('t');
      await host.awaitRefSuggest();
      expect(host.refSuggest('counterparty'), isShown);
      await host.keys.openPicker();
      expect(host.picker.searchText, 't');
    },
  );

  testWidgets('account: picker returns code and name', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'account',
        label: 'Рахунок',
        kind: FieldKind.account,
      ),
    );
    await host.editor.chooseButton.tap();
    await host.picker.table.rowWithText('Товари на складі').select();
    await host.picker.chooseButton.tap();
    expect(changes.last, (
      value: '281',
      repr: 'Товари на складі',
      commit: true,
    ));
  });

  testWidgets('read-only fields cannot be changed', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'vat',
        label: 'ПДВ',
        kind: FieldKind.amount,
        readOnly: true,
      ),
      value: '240.00',
    );
    expect(host.editor.text, '240,00');
    expect(host.editor.textField.isReadOnly, isTrue);
    await host.editor.enterText('1');
    await host.other.tap();
    expect(changes.where((c) => c.commit), isEmpty);
  });

  testWidgets('period: shown as ММ.РРРР, typed months commit YYYY-MM', (
    tester,
  ) async {
    const meta = FieldMeta(
      name: 'period',
      label: 'Період',
      kind: FieldKind.period,
      required: true,
    );
    final (changes, host) = await _pump(tester, meta, value: '2026-03');
    expect(host.editor.text, '03.2026');
    await host.editor.enterText('4.2026');
    expect(changes.last, (value: '2026-04', repr: null, commit: false));
    await host.other.tap();
    expect(changes.last, (value: '2026-04', repr: null, commit: true));
    expect(host.editor.text, '04.2026');

    // Garbage is flagged while typing and reverted on blur.
    await host.editor.enterText('13.2026');
    expect(host, showsText('Формат місяця: ММ.РРРР'));
    expect(host.editor.errorText, 'Формат місяця: ММ.РРРР');
    await host.other.tap();
    expect(host.editor.text, '03.2026');
  });

  // The same rule as for dates (no typed digit is lost): `12.20` on the way to
  // `12.2025` is December 2020, and a bare `1` on the way to `12` is January.
  for (final typed in ['12.2025', '2025-12']) {
    testWidgets('period: typing $typed reports no prefix as a month', (
      tester,
    ) async {
      final (changes, host) = await _pump(
        tester,
        _periodMeta,
        value: '2026-03',
      );
      for (var i = 1; i <= typed.length; i++) {
        await host.editor.enterText(typed.substring(0, i));
      }
      expect(changes.map((c) => c.value), everyElement('2025-12'));
      expect(changes, isNotEmpty);
      await host.editor.commitWith(TextInputAction.next);
      expect(changes.last, (value: '2025-12', repr: null, commit: true));
      expect(host.editor.text, '12.2025');
    });
  }

  testWidgets('period: a whole date typed by its first day is that month', (
    tester,
  ) async {
    final (changes, host) = await _pump(tester, _periodMeta);
    const typed = '01.12.2026';
    for (var i = 1; i <= typed.length; i++) {
      await host.editor.enterText(typed.substring(0, i));
      expect(host.editor.errorText, isNull, reason: typed.substring(0, i));
    }
    expect(changes.map((c) => c.value), everyElement('2026-12'));
    await host.other.tap();
    expect(changes.last, (value: '2026-12', repr: null, commit: true));
  });

  testWidgets('period: another day stays as typed, and the field asks for the '
      'month', (tester) async {
    final (changes, host) = await _pump(tester, _periodMeta);
    await host.editor.enterText('15.12.2026');
    await host.other.tap();
    expect(host.editor.text, '15.12.2026');
    expect(host.editor.errorText, 'Потрібен місяць, а не день: 12.2026');
    expect(changes.last, (value: null, repr: null, commit: true));

    await host.editor.enterText('12.2026');
    await host.other.tap();
    expect(host.editor.errorText, isNull);
    expect(changes.last, (value: '2026-12', repr: null, commit: true));
  });

  testWidgets('period: short forms commit on Enter and blur, current year', (
    tester,
  ) async {
    WorkingPeriodNotifier.now = () => DateTime(2026, 3, 20);
    addTearDown(() => WorkingPeriodNotifier.now = DateTime.now);
    final (changes, host) = await _pump(tester, _periodMeta, value: '2025-03');
    // A two-digit year means 2000 + yy, once the user commits the month.
    await host.editor.enterText('12.25');
    expect(changes, isEmpty);
    await host.editor.commitWith(TextInputAction.next);
    expect(changes.last, (value: '2025-12', repr: null, commit: true));
    // A bare month: the current year, not the field's; committed on blur.
    await host.editor.enterText('4');
    expect(changes, hasLength(1));
    await host.other.focus();
    expect(changes, hasLength(2));
    expect(changes.last, (value: '2026-04', repr: null, commit: true));
    expect(host.editor.text, '04.2026');
  });

  for (final (label, key) in [
    ('Ctrl+S', LogicalKeyboardKey.keyS),
    ('Ctrl+Enter', LogicalKeyboardKey.enter),
    ('Ctrl+P', LogicalKeyboardKey.keyP),
  ]) {
    testWidgets('period: $label commits a short form being typed', (
      tester,
    ) async {
      final (changes, host) = await _pump(
        tester,
        _periodMeta,
        value: '2026-03',
      );
      await host.editor.enterText('12.25');
      expect(changes, isEmpty);
      await host.keys.ctrl(key);
      expect(changes.single, (value: '2025-12', repr: null, commit: true));
      expect(host.editor.text, '12.2025');
    });
  }

  // A month typed into an empty field reaches the form
  // command Alt+F («Заповнити») without Enter or Tab.
  testWidgets('period: Alt+F commits a month typed into an empty field', (
    tester,
  ) async {
    final (changes, host) = await _pump(tester, _periodMeta);
    await host.editor.enterText('03.2026');
    await host.keys.alt(LogicalKeyboardKey.keyF);
    expect(changes.last, (value: '2026-03', repr: null, commit: true));
    expect(host.editor.text, '03.2026');
  });

  testWidgets('date: Alt+F commits a short form being typed', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      value: '2026-03-15',
    );
    await host.editor.enterText('221225');
    await host.keys.alt(LogicalKeyboardKey.keyF);
    expect(changes.single, (value: '2025-12-22', repr: null, commit: true));
  });

  // Checks the keys of the actions beside the places of a form: the module
  // reads the form as it currently is, including the typed date.
  for (final (name, press) in [
    (
      'Ctrl+Shift+F8',
      (FieldHostHarness h) => h.keys.ctrlShift(LogicalKeyboardKey.f8),
    ),
    ('Alt+Enter', (FieldHostHarness h) => h.keys.alt(LogicalKeyboardKey.enter)),
  ]) {
    testWidgets('date: $name commits a short form being typed', (tester) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
        value: '2026-03-15',
      );
      await host.editor.enterText('221225');
      await press(host);
      expect(changes.single, (value: '2025-12-22', repr: null, commit: true));
    });
  }

  testWidgets('period: the month picker switches years and picks a month', (
    tester,
  ) async {
    const meta = FieldMeta(
      name: 'period',
      label: 'Період',
      kind: FieldKind.period,
    );
    final (changes, host) = await _pump(tester, meta, value: '2026-03');
    await host.editor.button('Вибрати місяць (F4)').tap();
    final months = host.monthPicker;
    expect(months.year, 2026);
    await months.nextYear();
    expect(months.year, 2027);
    await months.choose(11);
    expect(changes.last, (value: '2027-11', repr: null, commit: true));
    expect(host.editor.text, '11.2027');
  });

  group('the list under a reference field', () {
    testWidgets('an account: the exact code first, no «Створити»', (
      tester,
    ) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(
          name: 'account',
          label: 'Рахунок',
          kind: FieldKind.account,
        ),
      );
      await host.editor.focus();
      await host.keys.typeText('361');
      await host.awaitRefSuggest();
      final list = host.refSuggest('account');
      expect(list.rows, contains('361 Розрахунки з вітчизняними покупцями'));
      expect(list.canCreate, isFalse);
      expect(list.rows[list.cursor], startsWith('361 '));
      await host.keys.enter();
      expect(changes.last, (
        value: '361',
        repr: 'Розрахунки з вітчизняними покупцями',
        commit: true,
      ));
      expect(host.other.hasFocus, isTrue);
    });

    testWidgets('a reference to a document: its matches, no «Створити»', (
      tester,
    ) async {
      final rpc = standardRpc()
        ..onValue(
          'doc.list',
          page([
            {
              'id': invoiceId,
              'type': 'trade.sales_invoice',
              'typeLabel': 'Реалізація товарів і послуг',
              'number': 'РН-0001',
              'date': '2026-11-02',
              r'counterparty$': 'ТОВ «Альфа»',
            },
          ]),
        );
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(
          name: 'base',
          label: 'Підстава',
          kind: FieldKind.ref,
          refType: 'trade.sales_invoice',
        ),
        rpc: rpc,
      );
      await host.editor.focus();
      await host.keys.typeText('0001');
      await host.awaitRefSuggest();
      final list = host.refSuggest('base');
      expect(list.rows.single, contains('РН-0001'));
      expect(list.details.single, 'ТОВ «Альфа»');
      expect(list.canCreate, isFalse);
      expect(rpc.lastParams('doc.list')['search'], '0001');
      await host.keys.enter();
      expect(changes.last.value, invoiceId);
      expect(host.other.hasFocus, isTrue);
    });
  });

  // A code of digits (by its semantic, its check or a digit pattern) takes only
  // digits, in every form; otherwise «РНОКПП керівника» would accept letters
  // and only warn.
  group('a code of digits', () {
    testWidgets('an РНОКПП: a letter is not typed, a paste keeps its digits, '
        'an eleventh digit is not typed', (tester) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(
          name: 'rnokpp',
          label: 'РНОКПП',
          kind: FieldKind.string,
          check: FieldCheck.rnokpp,
        ),
      );
      final field = host.editor;
      await field.enterText('3456ab');
      expect(field.text, '3456');
      await field.keys.typeAtCaret('Ш');
      expect(field.text, '3456');
      await field.enterText('UA 34-56 78 90 12');
      expect(field.text, '3456789012');
      expect(changes.last.value, '3456789012');
      await field.keys.typeAtCaret('7');
      expect(field.text, '3456789012');
      // A longer paste is refused whole, not cut into another code.
      await field.enterText('UA213223130000026007233566001');
      expect(field.text, '3456789012');
    });

    testWidgets('a code by a pattern of digits (the code of a tax office)', (
      tester,
    ) async {
      final (_, host) = await _pump(
        tester,
        const FieldMeta(
          name: 'taxOfficeCode',
          label: 'Код ДПІ',
          kind: FieldKind.string,
          semantic: FieldSemantic.code,
          constraints: FieldConstraints(pattern: r'^\d{4}$'),
        ),
      );
      await host.editor.enterText('ДПІ 26 50');
      expect(host.editor.text, '2650');
    });

    testWidgets('a code that is not of digits keeps what is typed', (
      tester,
    ) async {
      final (_, host) = await _pump(
        tester,
        const FieldMeta(
          name: 'kved',
          label: 'КВЕД',
          kind: FieldKind.string,
          semantic: FieldSemantic.code,
          constraints: FieldConstraints(
            pattern: r'^(\d{4,10}|\d+([.-]\d+){0,5})$',
          ),
        ),
      );
      await host.editor.enterText('62.01');
      expect(host.editor.text, '62.01');
    });
  });

  group('a password', () {
    const password = FieldMeta(
      name: 'password',
      label: 'Пароль',
      kind: FieldKind.string,
      masked: true,
      hint: 'Не коротше 8 символів',
    );

    testWidgets('is hidden; the eye shows it and is not a Tab stop; no '
        'suggestions; the tooltip has the hint, never the value', (
      tester,
    ) async {
      final (changes, host) = await _pump(tester, password);
      final field = host.editor;
      expect(field.isObscured, isTrue);
      expect(field.offersSuggestions, isFalse);
      await field.enterText('secret-1');
      expect(changes.last.value, 'secret-1');
      expect(field.hintTooltip, 'Не коротше 8 символів');

      await field.revealButton.tap();
      expect(field.isObscured, isFalse);
      await field.revealButton.tap();
      expect(field.isObscured, isTrue);

      await field.focus();
      await host.keys.tab();
      expect(host.other.hasFocus, isTrue, reason: 'the eye is for the mouse');
    });

    testWidgets('typed once (`RevealedPasswords`): shown from the start, the '
        'eye hides it, still a password', (tester) async {
      final (changes, host) = await _pump(tester, password, revealed: true);
      final field = host.editor;
      expect(field.isObscured, isFalse);
      expect(field.offersSuggestions, isFalse);
      await field.enterText('secret-1');
      expect(changes.last.value, 'secret-1');
      await field.revealButton.tap();
      expect(field.isObscured, isTrue);
    });
  });

  testWidgets('a read-only date or month asks for no format and has no '
      'picker button', (tester) async {
    for (final meta in const [
      FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
      FieldMeta(name: 'p', label: 'Місяць', kind: FieldKind.period),
    ]) {
      final (_, host) = await _pump(tester, meta, readOnly: true);
      expect(host.editor.placeholder, isNull, reason: meta.label);
      expect(host.editor.has(DsFieldButtonHarness.kind), isFalse);
    }
    final (_, host) = await _pump(
      tester,
      const FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date),
    );
    expect(host.editor.placeholder, 'ДД.ММ.РРРР');
  });

  testWidgets('a time of day asks for «ГГ:ХВ» unless read-only or the '
      'metadata has its own hint', (tester) async {
    const meta = FieldMeta(
      name: 'departure',
      label: 'Час виїзду',
      kind: FieldKind.string,
      semantic: FieldSemantic.time,
    );
    var (_, host) = await _pump(tester, meta);
    expect(host.editor.placeholder, 'ГГ:ХВ');
    (_, host) = await _pump(tester, meta, readOnly: true);
    expect(host.editor.placeholder, isNull);
    (_, host) = await _pump(
      tester,
      const FieldMeta(
        name: 'departure',
        label: 'Час виїзду',
        kind: FieldKind.string,
        semantic: FieldSemantic.time,
        hint: 'За графіком',
      ),
    );
    expect(host.editor.placeholder, 'За графіком');
  });

  testWidgets('the hint is the tooltip of the field, on a filled one too', (
    tester,
  ) async {
    const meta = FieldMeta(
      name: 'mileage',
      label: 'Норма',
      kind: FieldKind.string,
      hint: 'МР п. 1.8 Норм витрат палива: базова лінійна норма на 100 км',
    );
    final (_, host) = await _pump(tester, meta, value: '12');
    expect(host.editor.text, '12');
    expect(host.editor.hintTooltip, meta.hint);
  });

  testWidgets('every field is `field:<name>` in the semantics tree', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final (_, host) = await _pump(
      tester,
      const FieldMeta(name: 'number', label: 'Номер', kind: FieldKind.string),
    );
    expect(host.editor.inSemanticsTree, isTrue);
    semantics.dispose();
  });

  // A list of accounts of the accounting policy (`fxNonOperatingAccounts`,
  // `statements.elementsExclude`): `FieldMeta.multiple` of an account.
  group('a list of accounts', () {
    const meta = FieldMeta(
      name: 'fxNonOperatingAccounts',
      label: 'Рахунки неопераційних монетарних статей',
      kind: FieldKind.account,
      multiple: true,
    );

    testWidgets('typed codes commit as a list, each once, shown in one line', (
      tester,
    ) async {
      final (changes, host) = await _pump(tester, meta);
      await host.editor.enterText('14, 35 35;60');
      await host.editor.commitWith(TextInputAction.next);
      expect(changes.last.commit, isTrue);
      expect(changes.last.value, ['14', '35', '60']);
      expect(host.editor.editingValue.text, '14, 35, 60');
      // Letters are not typed: a code of the chart is digits.
      await host.editor.enterText('14, 6x');
      expect(host.editor.editingValue.text, '14, 6');
    });

    testWidgets('a saved list is one line; Shift+F4 clears it to «not set»', (
      tester,
    ) async {
      final (changes, host) = await _pump(tester, meta, value: ['14', '35']);
      expect(host.editor.editingValue.text, '14, 35');
      await host.editor.textField.tap();
      await host.keys.clear();
      expect(changes.last, (value: null, repr: null, commit: true));
      expect(host.editor.editingValue.text, isEmpty);
    });

    testWidgets('F4 adds an account of the chart at the end of the list', (
      tester,
    ) async {
      final (changes, host) = await _pump(tester, meta, value: ['14']);
      await host.editor.textField.tap();
      await host.keys.openPicker();
      final picker = host.first(AccountPickerDialogHarness.kind);
      expect(picker, isShown);
      await picker.chooseText('361');
      expect(picker, isNotShown);
      expect(changes.last.commit, isTrue);
      expect(changes.last.value, ['14', '361']);
      expect(host.editor.editingValue.text, '14, 361');
      // The focus stays in the field, so the next account is just another F4
      // away.
      expect(host.editor.textField.hasFocus, isTrue);
    });
  });
}
