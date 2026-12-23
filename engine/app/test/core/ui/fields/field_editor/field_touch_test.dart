// Tests form fields under a finger: the on-screen keyboard a field requests,
// date quick keys as buttons, a value that the on-screen keyboard does not
// erase, the list under a reference field kept inside the screen and above the
// on-screen keyboard, and the hints a mouse reads by hovering. Everything for a
// finger is on only in touch mode: each test checks that the mouse and the
// keyboard behave as before. The fields belong to a synthetic model: what a
// field does comes from its metadata, never from the code of a type.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/ui/catalog_card.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import 'field_editor_harness.dart';

typedef Change = ({Object? value, String? repr, bool commit});

/// The server's business date in these tests.
const _today = '2026-03-20';

const _date = FieldMeta(name: 'date', label: 'Дата', kind: FieldKind.date);

const _hinted = FieldMeta(
  name: 'purpose',
  label: 'Призначення платежу',
  kind: FieldKind.string,
  hint: 'Текст для банку: номер і дата рахунку, сума ПДВ, як у виписці',
);

const _counterparty = FieldMeta(
  name: 'counterparty',
  label: 'Контрагент',
  kind: FieldKind.ref,
  refType: 'counterparty',
);

/// One editor of [meta] in a window of size [window] under the app's
/// [InputModeScope] (which is above the navigator, so menus and tooltips are
/// under it too), [align]ed in the window, with a plain text field `other`
/// below.
Future<(List<Change>, FieldHostHarness)> _pump(
  WidgetTester tester,
  FieldMeta meta, {
  Object? value,
  String? repr,
  Size window = const Size(800, 600),
  double width = 300,
  Alignment align = Alignment.topLeft,
  bool autofocus = false,
  Map<String, String>? disabledOptions,
  double sideMenu = 0,
}) async {
  await initializeDateFormatting('uk_UA');
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final changes = <Change>[];
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(standardRpc()),
        businessTodayProvider.overrideWithValue(_today),
        // There is a card for a new item, so the list offers «Створити».
        catalogCardOpenerProvider.overrideWithValue((_, _) async => null),
      ],
      child: InputModeScope(
        child: MaterialApp(
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          supportedLocales: const [Locale('uk', 'UA')],
          locale: const Locale('uk', 'UA'),
          home: Scaffold(
            body: _BesideMenu(
              width: sideMenu,
              child: Padding(
                padding: const EdgeInsets.all(DsSpace.lg),
                child: Align(
                  alignment: align,
                  child: SizedBox(
                    width: width,
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        FieldEditor(
                          meta: meta,
                          value: value,
                          repr: repr,
                          autofocus: autofocus,
                          disabledOptions: disabledOptions,
                          onChanged: (v, r, {required commit}) =>
                              changes.add((value: v, repr: r, commit: commit)),
                        ),
                        const SizedBox(height: DsSpace.lg),
                        const TextField(key: Key('other')),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (changes, FieldHostHarness(tester));
}

/// The app's pages are to the right of the side menu, in their own overlay (the
/// shell navigator). Puts [child] in such an overlay [width] pixels from the
/// left edge; `0` means the whole window.
class _BesideMenu extends StatelessWidget {
  const _BesideMenu({required this.width, required this.child});

  final double width;
  final Widget child;

  @override
  Widget build(BuildContext context) => width == 0
      ? child
      : Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(width: width),
            Expanded(
              child: Overlay(
                initialEntries: [OverlayEntry(builder: (_) => child)],
              ),
            ),
          ],
        );
}

InputMode _mode(FieldHostHarness host) =>
    host.first(InputModeScopeHarness.kind).mode;

void main() {
  group('a date', () {
    testWidgets('a finger gets the keyboard of digits; the mouse and the '
        'keyboard keep the keyboard of text', (tester) async {
      final (_, host) = await _pump(tester, _date, value: '2026-03-14');
      final field = host.editor;
      await field.click();
      expect(_mode(host), InputMode.pointer);
      expect(field.keyboardType, TextInputType.text);
      expect(field.buttonTooltips, ['Календар (F4)']);

      await field.touch();
      expect(_mode(host), InputMode.touch);
      expect(field.keyboardType, TextInputType.number);
      expect(field.buttonTooltips, [
        'Вибрати дату',
      ], reason: 'one button: the field keeps its width');
    });

    testWidgets('a letter of the screen keyboard over the selected date '
        'leaves the date; a digit replaces it as on a keyboard', (
      tester,
    ) async {
      final (changes, host) = await _pump(tester, _date, value: '2026-03-14');
      final field = host.editor;
      await field.touch();
      await field.selectAllText();
      await field.typeOnScreen('а');
      expect(field.text, '14.03.2026');
      await field.typeOnScreen(',');
      expect(field.text, '14.03.2026');
      expect(changes, isEmpty, reason: 'nothing was typed that a date takes');

      await field.typeOnScreen('050426');
      expect(field.text, '050426', reason: 'no digit is lost');
      await host.other.touch();
      expect(changes.last, (value: '2026-04-05', repr: null, commit: true));
    });

    testWidgets('т, + and - of a screen keyboard do what their keys do', (
      tester,
    ) async {
      final (changes, host) = await _pump(tester, _date, value: '2026-03-14');
      final field = host.editor;
      await field.touch();
      await field.typeOnScreen('+');
      expect(field.text, '15.03.2026');
      expect(changes.last, (value: '2026-03-15', repr: null, commit: true));
      await field.typeOnScreen('-');
      await field.typeOnScreen('-');
      expect(field.text, '13.03.2026');
      await field.typeOnScreen('т');
      expect(field.text, '20.03.2026', reason: 'the business date');
      expect(changes.last, (value: _today, repr: null, commit: true));

      // While a date is typed, «-» is a separator.
      await field.selectAllText();
      await field.typeOnScreen('31-12-2025');
      expect(field.text, '31-12-2025');
      await host.other.touch();
      expect(changes.last, (value: '2025-12-31', repr: null, commit: true));
    });

    testWidgets('the button of the date: today, the next day, the day before '
        'and the calendar', (tester) async {
      final (changes, host) = await _pump(tester, _date, value: '2026-03-14');
      final field = host.editor;
      await field.touch();
      await field.dateMenuButton.tap();
      final menu = MenuHarness(tester);
      expect(menu.labels, [
        'Сьогодні',
        'Наступний день',
        'Попередній день',
        'Календар…',
      ]);
      await menu.entry('Наступний день').tap();
      expect(field.text, '15.03.2026');
      expect(changes.last, (value: '2026-03-15', repr: null, commit: true));

      await field.dateMenuButton.tap();
      await MenuHarness(tester).entry('Попередній день').tap();
      expect(changes.last, (value: '2026-03-14', repr: null, commit: true));

      await field.dateMenuButton.tap();
      await MenuHarness(tester).entry('Сьогодні').tap();
      expect(changes.last, (value: _today, repr: null, commit: true));

      await field.dateMenuButton.tap();
      await MenuHarness(tester).entry('Календар…').tap();
      expect(host.has(DatePickerHarness.kind), isTrue);
    });

    testWidgets('an empty date offers today and the calendar only', (
      tester,
    ) async {
      final (changes, host) = await _pump(tester, _date);
      await host.editor.touch();
      await host.editor.dateMenuButton.tap();
      final menu = MenuHarness(tester);
      expect(menu.labels, ['Сьогодні', 'Календар…']);
      await menu.entry('Сьогодні').tap();
      expect(host.editor.text, '20.03.2026');
      expect(changes.last, (value: _today, repr: null, commit: true));
    });

    testWidgets('with the mouse the button opens the calendar at once', (
      tester,
    ) async {
      final (_, host) = await _pump(tester, _date, value: '2026-03-14');
      await host.editor.click();
      await host.editor.calendarButton.click();
      expect(MenuHarness(tester).isOpen, isFalse);
      expect(host.has(DatePickerHarness.kind), isTrue);
    });
  });

  group('a number', () {
    for (final (kind, decimal) in [
      (FieldKind.amount, true),
      (FieldKind.qty, true),
      (FieldKind.int_, false),
    ]) {
      testWidgets('${kind.name}: the keyboard of digits'
          '${decimal ? ' and the decimal separator' : ''}', (tester) async {
        final (_, host) = await _pump(
          tester,
          FieldMeta(name: 'amount', label: 'Сума', kind: kind),
        );
        expect(
          host.editor.keyboardType,
          TextInputType.numberWithOptions(decimal: decimal, signed: true),
        );
      });
    }

    testWidgets('a comma of the screen keyboard is the decimal separator; '
        'a letter over the selected sum leaves it', (tester) async {
      final (changes, host) = await _pump(
        tester,
        const FieldMeta(name: 'amount', label: 'Сума', kind: FieldKind.amount),
        value: '100.00',
      );
      final field = host.editor;
      await field.touch();
      await field.selectAllText();
      await field.typeOnScreen('х');
      expect(field.text, '100,00');
      await field.selectAllText();
      await field.typeOnScreen('1234,5');
      await host.other.touch();
      expect(changes.last, (value: '1234.50', repr: null, commit: true));
      expect(field.text.replaceAll('\u00a0', ' '), '1 234,50');
    });
  });

  testWidgets('a month: the keyboard of digits for a finger', (tester) async {
    final (changes, host) = await _pump(
      tester,
      const FieldMeta(name: 'period', label: 'Період', kind: FieldKind.period),
      value: '2026-03',
    );
    final field = host.editor;
    expect(field.keyboardType, TextInputType.text);
    await field.touch();
    expect(field.keyboardType, TextInputType.number);
    expect(field.buttonTooltips, ['Вибрати місяць']);
    await field.selectAllText();
    await field.typeOnScreen('а');
    expect(field.text, '03.2026');
    await field.typeOnScreen('122025');
    await host.other.touch();
    expect(changes.last, (value: '2025-12', repr: null, commit: true));
  });

  group('the hint of a field', () {
    testWidgets('a finger reads the whole hint by «ⓘ»; the mouse has no «ⓘ» '
        'and reads it by hovering', (tester) async {
      final (_, host) = await _pump(tester, _hinted, value: 'Оплата');
      final field = host.editor;
      expect(field.hasInfoButton, isFalse);
      expect(field.hintTooltip, _hinted.hint);

      await field.touch();
      expect(field.hasInfoButton, isTrue);
      final info = field.infoButton;
      expect(info.message, _hinted.hint);
      expect(info.isShowing, isFalse);
      await info.tap();
      expect(info.isShowing, isTrue);
      // The next touch anywhere dismisses it.
      await host.other.touch();
      await tester.pump(const Duration(seconds: 1));
      expect(info.isShowing, isFalse);
    });

    testWidgets('a field with no hint has no «ⓘ»', (tester) async {
      final (_, host) = await _pump(
        tester,
        const FieldMeta(name: 'code', label: 'Код', kind: FieldKind.string),
      );
      await host.editor.touch();
      expect(host.editor.hasInfoButton, isFalse);
    });

    testWidgets('a list field shows its hint by a long press of a finger', (
      tester,
    ) async {
      const meta = FieldMeta(
        name: 'kind',
        label: 'Вид договору',
        kind: FieldKind.enum_,
        hint: 'Від виду залежить, які документи можна вводити за договором',
        enumValues: [
          EnumValue(value: 'SALE', label: 'З покупцем'),
          EnumValue(value: 'PURCHASE', label: 'З постачальником'),
        ],
      );
      final (_, host) = await _pump(tester, meta, value: 'SALE');
      await host.other.touch();
      await host.editor.touchAndHold();
      expect(host.screen.hasText(meta.hint!), isTrue);
      expect(
        host.editor.dropdown.isOpen,
        isFalse,
        reason: 'the long press is not a tap: the list stays closed',
      );
    });
  });

  group('the variants of a list', () {
    const meta = FieldMeta(
      name: 'rate',
      label: 'Ставка ПДВ',
      kind: FieldKind.enum_,
      enumValues: [
        EnumValue(value: 'R20', label: '20 %', hint: 'Основна ставка'),
        EnumValue(value: 'R7', label: '7 %'),
        EnumValue(value: 'R0', label: '0 %'),
      ],
    );
    const why = 'Потрібне право «Пільгові ставки»';

    testWidgets('a finger that taps a variant it cannot choose is told why; '
        'the list stays open', (tester) async {
      final (changes, host) = await _pump(
        tester,
        meta,
        value: 'R20',
        disabledOptions: const {'R0': why},
      );
      final list = host.editor.dropdown;
      await list.touch();
      expect(list.isOpen, isTrue);
      expect(list.optionHint, 'Основна ставка');
      await list.touchOption('0 %');
      expect(list.isOpen, isTrue);
      expect(list.optionHint, why);
      expect(changes, isEmpty);
      await list.touchOption('7 %');
      expect(list.isOpen, isFalse);
      expect(changes.last.value, 'R7');
    });

    testWidgets('a long press of a variant shows its explanation and does '
        'not choose it', (tester) async {
      final (changes, host) = await _pump(tester, meta, value: 'R7');
      final list = host.editor.dropdown;
      await list.touch();
      expect(list.optionHint, '');
      await list.touchAndHoldOption('20 %');
      expect(list.optionHint, 'Основна ставка');
      expect(list.isOpen, isTrue);
      expect(changes, isEmpty);
    });

    testWidgets('the mouse on a variant it cannot choose: nothing, as before', (
      tester,
    ) async {
      final (changes, host) = await _pump(
        tester,
        meta,
        value: 'R20',
        disabledOptions: const {'R0': why},
      );
      final list = host.editor.dropdown;
      await list.click();
      await list.clickOption('0 %');
      expect(list.isOpen, isTrue);
      expect(list.optionHint, 'Основна ставка');
      expect(changes, isEmpty);
    });
  });

  group('the list under a reference field', () {
    testWidgets(
      'on a phone: inside the screen, as wide as it less the '
      'margins, above the screen keyboard; «Створити» and «Відкрити список» in sight',
      (tester) async {
        final (_, host) = await _pump(
          tester,
          _counterparty,
          window: WindowSize.phone,
          width: 170,
          align: Alignment.centerRight,
        );
        final field = host.editor;
        await field.touch();
        // The screen keyboard opens under the field that took the focus.
        tester.view.viewInsets = const FakeViewPadding(bottom: 300);
        addTearDown(tester.view.resetViewInsets);
        await tester.pumpAndSettle();
        await host.awaitRefSuggest();
        final list = host.refSuggest('counterparty');
        final screen = Offset.zero & WindowSize.phone;
        final visible = Rect.fromLTRB(0, 0, screen.width, screen.height - 300);
        expect(list.rect.width, WindowSize.phone.width - 2 * DsSpace.md);
        expect(list.rect.left, greaterThanOrEqualTo(0));
        expect(list.rect.right, lessThanOrEqualTo(screen.width));
        for (final row in [list.createRowRect, list.openListRowRect]) {
          expect(visible.contains(row.topLeft), isTrue, reason: '$row');
          expect(
            visible.contains(row.bottomRight - const Offset(1, 1)),
            isTrue,
          );
        }
        expect(list.showsKeys, isFalse, reason: 'a finger has no Ins and F4');
      },
    );

    testWidgets('on a phone with the side menu: the list stays in the area '
        'of the page, right of the menu', (tester) async {
      const menu = 77.0;
      final (_, host) = await _pump(
        tester,
        _counterparty,
        window: WindowSize.phone,
        width: 280,
        sideMenu: menu,
      );
      await host.editor.touch();
      await host.awaitRefSuggest();
      final list = host.refSuggest('counterparty');
      expect(list.rect.left, menu + DsSpace.md);
      expect(list.rect.right, WindowSize.phone.width - DsSpace.md);
    });

    testWidgets('a field at the right edge of a narrow window: the list does '
        'not leave the window on the left', (tester) async {
      final (_, host) = await _pump(
        tester,
        _counterparty,
        window: const Size(640, 700),
        width: 150,
        align: Alignment.topRight,
      );
      await host.editor.click();
      await host.awaitRefSuggest();
      final list = host.refSuggest('counterparty');
      expect(list.rect.width, RefSuggestList.minWidth);
      expect(list.rect.left, greaterThanOrEqualTo(0));
      expect(list.rect.right, lessThanOrEqualTo(640));
      expect(list.showsKeys, isTrue);
    });

    testWidgets('on the desktop: as before — 360 wide, under the field, the '
        'keys named', (tester) async {
      final (_, host) = await _pump(tester, _counterparty, width: 200);
      final field = host.editor;
      await field.click();
      await host.awaitRefSuggest();
      final list = host.refSuggest('counterparty');
      expect(list.rect.width, RefSuggestList.minWidth);
      expect(list.rect.left, field.rect.left);
      expect(list.rect.top, greaterThan(field.rect.bottom));
      expect(list.showsKeys, isTrue);
    });

    testWidgets('little room under the field: the matches scroll, the two '
        'rows stay', (tester) async {
      final (_, host) = await _pump(
        tester,
        _counterparty,
        window: const Size(800, 300),
      );
      await host.editor.click();
      await host.awaitRefSuggest();
      final list = host.refSuggest('counterparty');
      expect(list.maxHeight, isNotNull);
      expect(list.rect.bottom, lessThanOrEqualTo(300));
      expect(list.openListRowRect.bottom, lessThanOrEqualTo(300));
    });
  });

  group('the labels of the buttons of a field', () {
    testWidgets('a reference field: with the keys for the mouse, without '
        'them for a finger', (tester) async {
      final (_, host) = await _pump(
        tester,
        _counterparty,
        value: alphaId,
        repr: 'ТОВ «Альфа»',
      );
      final field = host.editor;
      expect(field.buttonTooltips, [
        'Відкрити (Ctrl+Shift+F4)',
        'Очистити (Shift+F4)',
        'Вибрати (F4)',
      ]);
      await field.touch();
      expect(field.buttonTooltips, ['Відкрити', 'Очистити', 'Вибрати']);
    });
  });

  testWidgets('rows of fields: «Додати рядок» without Ins and «Видалити '
      'рядок» without Del for a finger', (tester) async {
    tester.view.physicalSize = const Size(800, 600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      InputModeScope(
        child: MaterialApp(
          home: Scaffold(
            body: DsFieldRows(
              rowCount: 1,
              rowKey: (i) => 'r$i',
              cells: (context, i) => const [
                SizedBox(width: 200, child: TextField()),
              ],
              addLabel: 'Додати рядок',
              onAdd: () {},
              onRemove: (_) {},
            ),
          ),
        ),
      ),
    );
    final rows = ScreenHarness(tester).first(DsFieldRowsHarness.kind);
    expect(rows.addButton.label, 'Додати рядок (Ins)');
    expect(rows.removeButton(0).tooltip, 'Видалити рядок (Del)');
    await rows.addButton.touch();
    expect(rows.addButton.label, 'Додати рядок');
    expect(rows.removeButton(0).tooltip, 'Видалити рядок');
  });

  testWidgets('the focused field scrolls into sight when the screen keyboard '
      'opens', (tester) async {
    tester.view.physicalSize = WindowSize.phone;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    addTearDown(tester.view.resetViewInsets);
    await initializeDateFormatting('uk_UA');
    await tester.pumpWidget(
      ProviderScope(
        overrides: [rpcProvider.overrideWithValue(FakeRpc())],
        child: InputModeScope(
          child: MaterialApp(
            home: Scaffold(
              body: SingleChildScrollView(
                padding: const EdgeInsets.all(DsSpace.lg),
                child: Column(
                  children: [
                    for (var i = 0; i < 14; i++)
                      Padding(
                        padding: const EdgeInsets.only(bottom: DsSpace.xl),
                        child: FieldEditor(
                          meta: FieldMeta(
                            name: 'f$i',
                            label: 'Поле $i',
                            kind: FieldKind.string,
                          ),
                          value: null,
                          onChanged: (_, _, {required commit}) {},
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final host = FieldHostHarness(tester);
    // The lowest field in the window (the 14th is under its bottom edge).
    final low = host.fields.lastWhere(
      (f) => f.rect.bottom <= WindowSize.phone.height,
    );
    expect(low.rect.bottom, greaterThan(WindowSize.phone.height - 300));
    await low.touch();
    expect(low.hasFocus, isTrue);
    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    await tester.pumpAndSettle();
    expect(
      low.rect.bottom,
      lessThanOrEqualTo(WindowSize.phone.height - 300),
      reason: 'the field is above the screen keyboard',
    );
  });
}
