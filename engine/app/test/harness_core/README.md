# Харнеси віджет-тестів

Тест говорить з інтерфейсом лише через харнес — об'єкт, який знає, як знайти компонент і що з ним можна зробити. Харнеси складаються так само, як компоненти: харнес форми документа віддає харнеси полів, таблиці, панелі проводок; харнес діалогу — свої кнопки.

```dart
import '../../../harness_core/harness.dart';

final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
final form = app.documentForm;
expect(form.field('counterparty').text, 'ТОВ «Альфа»');
final goods = form.table('goods');
await goods.select(0, 'Кількість');
await goods.typeCell('3');
expect(form.total('total'), '2 160,00');
await form.post();                         // Ctrl+Enter
expect(app.screen.snack.message, 'Документ проведено');
```

Зразки: `test/features/documents/document_form_page/document_form_page_test.dart`, `test/features/catalogs/catalog_item_page/catalog_tables_test.dart`, `test/core/ui/ds/fields/fields_test.dart`. Тести самої бібліотеки — `test/harness_core/harness_core_test.dart`, `test/core/ui/ds/ds_test.dart`.

## Де що лежить (папка на компонент, дзеркально до `lib/`)

- `lib/<шлях>/<D>/<D>.dart` ↔ `test/<шлях>/<D>/<D>_harness.dart` + `<D>_test.dart` (інші тести з іншими іменами — у тій самій папці). Так для кожного компонента `lib/core/ui/ds/<категорія>/<компонент>/`, генеричних віджетів `lib/core/ui/`, `lib/shell/` і кожної сторінки й діалогу `lib/features/<фіча>/`.
- Ядро — `test/harness_core/`: `core.dart` (базовий `Harness`, `HarnessKind`, `WidgetHarness`, `ScreenHarness`, миша), `keyboard.dart`, `matchers.dart`, `test_app_harness.dart`, `builds.dart` (`BuildWatch` — скільки разів будувались віджети від певної миті), `clipping.dart` (`clippedTexts()` — тексти, які екран показує не повністю: за `maxLines` чи «…», ширші або вищі за своє поле; `ellipsizedCells()` — клітинки й заголовки колонок таблиць, обрізані з «…»; прогін екранів), `screen_rules.dart` (закритий перелік правил прогону екранів `ScreenRule` зі станом кожного «гейт» / «звітує» в одному місці і пошуком їхніх порушень на екрані; прогін — `test/architecture/screens/`, README там) і барель `harness.dart`.
- Барель `harness.dart` експортує ядро і всі спільні харнеси: `ds/` (через `test/core/ui/ds/ds_harness.dart`), `core/ui`, `shell`, генеричні екрани (форма й журнал документів, список і картка довідника, звіт, обробка, вхід, сітка ТЧ) і харнеси фіч, які вживають тести інших фіч. Харнес лише однієї сторінки тест імпортує відносно.
- Спільні частини категорії `ds/` — у файлі категорії (`ds/fields/fields_harness.dart`: `DecoratedField`; `ds/grid/grid_style_harness.dart`: `GridLookHarness`). Галерея вимірювальних тестів `ds/` — `test/core/ui/ds/gallery_harness.dart` (`pumpComponent`), не в барелі.
- Назва класу — `<Віджет>Harness`. Якщо харнес названо інакше (`DocumentFormHarness` для `DocumentFormPage`) або один харнес покриває кілька віджетів — запис у `test/architecture/component_harness_map.dart`.

## Як додати метод

1. Метод потрібен двом фічам або за змістом належить спільному компоненту (поле, таблиця, діалог, форма документа) — він іде в харнес **цього компонента** в бібліотеці, а не в харнес сторінки. Харнес сторінки лишається тонким: склад з бібліотечних частин + специфіка екрана.
2. Нових підкласів «extra» і розширень на бібліотечних харнесах у папках фіч не заводять.
3. Харнес нового компонента — у дзеркальній папці, разом із тестом, що його вживає; спільний — додай у барель.
4. Самоперевірка: `flutter test test/architecture`.

## Правила

1. У `*_test.dart` поза `test/harness_core/` і `*_harness.dart` немає `find.*`, `tester.tap`, `tester.enterText`, `tester.sendKeyEvent` (і `sendKeyDownEvent` / `sendKeyUpEvent`), `tester.widget<…>`, `tester.state<…>`, `tester.getSize` / `getRect` / `getTopLeft`, `tester.element`, матчерів `findsOneWidget` / `findsNothing` / `findsWidgets` / `findsNWidgets`. Також `tester.longPress`, `drag`, `createGesture` (миша — `h.hover()`, `h.click()`). Це перевіряє `test/architecture/harness_only_test.dart`; винятків за файлами немає. Дозволено: `tester.pumpWidget`, `tester.view`, `addTearDown`, `pumpApp`, `FakeRpc`.
2. Сирі finder-и пишуть лише всередині класів харнесів (`test/harness_core/`, `*_harness.dart`): `inside(...)`, `keyed(...)`, `child(...)`.
3. Getter-и щоразу шукають заново: харнес нічого не кешує, той самий об'єкт читає перебудоване дерево.
4. Передусім — за семантичним ідентифікатором (`field:<name>`, `action:<id>`, `grid:<id>`, `dialog:<id>`, `page:<route>`), тим самим, яким шукають `integration_test` і Playwright; запасний шлях — компоненти `ds/` за типом віджета, поле — за `FieldEditor.meta.name`, частини екрана — за наявними ключами. Текст — для перевірок, а не для пошуку (виняток — рядок списку чи пункт меню без ключа: `rowWithText`, `entry(label)`).
5. Діалоги, меню, списки й снекбари живуть в overlay — їх шукають на екрані: `app.screen.dialog`, `harness.screen.picker`.
6. **Харнес — стан і дії, без перевірок:** у `test/harness_core/**` і `*_harness.dart` немає `expect(`, `expectLater(`, `fail(`, `markTestSkipped(`; немає читань через `as dynamic` чи порівняння `runtimeType` — лише публічні getter-и й ключі (`test/architecture/harness_purity_test.dart`).
7. Кожен компонент має харнес і дзеркальну пару файлів, харнес вживається хоча б в одному тесті (`test/architecture/component_harness_test.dart`, без allow-list-ів).
8. Нових ключів у `lib/` заради тесту не додають. Якщо харнес не може знайти компонент, додається семантичний ключ на компонент `ds/` (з поясненням у звіті).

## Як знайти харнес

Вхід:
- `pumpApp` → `app.screen` (увесь екран), `app.harness(XHarness.kind)`, іменовані `app.shell`, `app.documentForm`, `app.journal`, `app.catalogList`, `app.catalogItem`, `app.report`, `app.processor`, `app.login`;
- власний `tester.pumpWidget(...)` → `ScreenHarness(tester)`.

Пошук у будь-якому харнесі (у межах його кореня):

| Виклик | Що повертає |
|---|---|
| `h.first(K.kind)`, `h.last(...)`, `h.at(K.kind, i)`, `h.all(K.kind)` | Перший, останній, i-й, усі компоненти виду `K` |
| `h.byKey(K.kind, Key('…'))` | Компонент із ключем — на ньому, усередині чи навколо (ключ `DangerButton` лежить на кнопці Material, ключ `AppDialog` — на `Dialog`) |
| `h.byId(K.kind, 'field:counterparty', fallback: …)` | Компонент за семантичним ідентифікатором; `fallback` — finder без семантики. `h.hasId(id)`, `h.semanticsIds` — що є в дереві |
| `h.grid('journal.sales_invoice')`, `h.page('/documents/:id')`, `screen.dialogWithId('confirm')` | Таблиця, сторінка, діалог за ідентифікатором |
| `h.where(K.kind, (x) => …, what: '…')` | Перший, для якого виконується умова |
| `h.maybe(K.kind)`, `h.count(K.kind)`, `h.has(K.kind)`, `h.single(K.kind)` | `null`, кількість, наявність, рівно один |
| `h.field('counterparty')`, `h.fields` | `FieldHarness` за `meta.name` |
| `h.button(key)`, `h.buttonLabelled('Записати (Ctrl+S)')`, `h.buttonWithTooltip('Наступний місяць')`, `h.buttonLabels` | Кнопки |
| `h.textField('Назва')` | Звичайний `TextField` за підписом |
| `screen.dialog`, `confirmDialog`, `unsavedDialog(prefix: 'doc-leave')`, `drillMenu`, `monthPicker`, `datePicker`, `picker`, `dialogCount` | Верхній діалог свого виду |
| `screen.snack`, `screen.snackMessages`, `MenuHarness(tester)` | Снекбар, відкрите меню |

Харнеси бібліотеки:

| Компонент | Харнес |
|---|---|
| `FieldEditor` | `FieldHarness`: `text`, `value`, `label`, `errorText`, `isReadOnly`, `enterText`, `commit`, `commitText`, `openPicker` (F4), `clear` (Shift+F4), `openItem` (Ctrl+Shift+F4), `choose`, `toggle`, `chooseButton`, `clearButton`, `calendarButton` |
| `TextField`, `DsSearchField`, `DsValueField`, `DsReadOnlyField` | `TextFieldHarness`, `DsSearchFieldHarness` (`search` з паузою debounce, `clear`), `DsValueFieldHarness`, `DsReadOnlyFieldHarness` |
| `DsDropdownField`, `DsInlineDropdown`, `DsCheckboxField`, `DsFieldButton` | `DsDropdownHarness` (`value`, `options`, `open`, `choose`), `DsInlineDropdownHarness`, `DsCheckboxHarness`, `DsFieldButtonHarness` |
| Кнопки Material, `DangerButton`, `BusyButton`, `ToolbarIconButton`, `CreateButton`, `GenerateButton`, `SplitButton` / `PrintButton` | `ButtonHarness` (`label`, `isEnabled`, `tooltip`, `look`, `isBusy`, `hasAutofocus`, кольори), `DangerButtonHarness`, `BusyButtonHarness`, `ToolbarIconButtonHarness`, `CreateButtonHarness`, `GenerateButtonHarness`, `SplitButtonHarness` (`openMenu`) + `MenuHarness` |
| `DenseTable` | `DenseTableHarness`: `columns`, `rowCount`, `row(i)`, `rowWithText`, `cell(i, 'Колонка')`, `columnTexts`, `selectedIndex`, `selectedPosition`, `sort`, `sortBy`, `select`, `openSelected` (Enter), `insert` (Ins), `copySelected` (F9), `deleteSelected` (Del), `footer`, `emptyText` |
| `SimpleTable`, `KeyValueList`, `KeyValueLine`, `GridFooter` | `SimpleTableHarness`, `KeyValueListHarness`, `KeyValueLineHarness`, `GridFooterHarness` |
| `TableSectionGrid` | `TableSectionGridHarness`: `cell(r, 'Кількість')`, `cellError`, `currentCell`, `isEditing`, `editor`, `select`, `typeCell`, `typeInto`, `insertRow`, `deleteRow`, `copyRow`, `moveRowUp/Down`, `openPicker`, `cancelEdit`, `chooseEnum` |
| `ReportTable` | `ReportTableHarness`: `cell(рядок, колонка)`, `cellAt(path, key)`, `rowPaths`, `totals`, `toggle`, `sortBy`, `drill`, `openSortMenu` |
| `AppDialog`, `showConfirmDialog`, `showUnsavedChangesDialog`, `DrillMenuDialog`, `showMonthPicker` | `AppDialogHarness` (`title`, `actionRowLabels`, `primaryButton`, `dismissButton`, `confirm`, `dismiss`, `submit` = Ctrl+Enter, `close` = Esc, `closeButton`), `ConfirmDialogHarness`, `UnsavedChangesDialogHarness` (`stay`, `discard`, `saveAndClose`), `DrillMenuDialogHarness`, `MonthPickerDialogHarness` |
| Календар поля дати (`showAppDatePicker`, F4) | `DatePickerHarness`: `chooseDay`, `confirm`, `cancel` |
| Вікна вибору (`CatalogPickerDialog`, `DocumentPickerDialog`, `AccountPickerDialog`) | `PickerDialogHarness`: `search`, `table`, `chooseSelected` (Enter), `chooseText`, `chips`, `toggleShowAll`, `create` (Ins), `createButton` |
| `PageFrame`, `TitledCard`, `SectionTitle`, `BusyBar` | `PageFrameHarness` (`title`, `subtitle`, `actions`, `back`), `TitledCardHarness`, `SectionTitleHarness`, `BusyBarHarness` |
| `AppTabBar`, `SectionTabs`, `AppSegmented` | `AppTabBarHarness` (`labels`, `selectedLabel`, `tab`, `select`, `next` = Ctrl+PgDn), `SectionTabsHarness`, `AppSegmentedHarness` |
| `NoticeBanner` / `ErrorBanner`, `StatusBadge` / `DocStatusBadge`, `StatusPill`, `StatusDot`, снекбар | `NoticeBannerHarness`, `StatusBadgeHarness`, `StatusPillHarness`, `StatusDotHarness`, `SnackHarness` |
| `AsyncView`, `ErrorPanel`, `LoadingIndicator`, `EmptyState`, `SplitPane` | `AsyncViewHarness`, `ErrorPanelHarness` (`retry`), `LoadingHarness`, `EmptyStateHarness`, `SplitPaneHarness` |
| Оболонка, палітра Ctrl+K | `AppShellHarness` (`sections`, `openSection`, `sectionByKey`, `baseLabel`, `periodLabel`, `openPeriod`, `openPalette`), `CommandPaletteHarness` |
| Форма документа | `DocumentFormHarness`: `title`, `subtitle`, `status`, `field`, `number`, `table(name)`, `tableTab`, `showTable`, `total`, `banner`, `loadError`, `saveButton`, `postButton`, `unpostButton`, `save` (Ctrl+S), `post` (Ctrl+Enter), `close` (Esc), `openMore`, `copy`, `toggleDeletionMark`, `enterBasedOn`, `openPanel`, `panels` (`DocumentPanelsHarness`) |
| Журнал, довідник, картка, звіт, обробка, вхід | `DocumentJournalHarness` (+ `CreateTypeDialogHarness`), `CatalogListHarness`, `CatalogItemHarness` (+ `CatalogTablesHarness`), `ReportViewerHarness`, `ProcessorHarness`, `LoginHarness` |
| Будь-що інше | `WidgetHarness.kind` / `WidgetHarness.ofType<T>()`: `text`, `value` (`Text.data`), `textStyle`, `tap`. У тестах — лише поки немає харнеса сторінки |

## Стан, перевірки, дії

- Стан: `exists`, `isVisible` (у дереві й досяжний для кліку, не під бар'єром діалогу), `isEnabled`, `hasFocus`, `text`, `texts`, `textStyle`, `size`, `rect`, `center`, `countText`, `hasText`, `hasTooltip`, `tooltipMessages` (підказки під компонентом, і ті, що поза деревом семантики).
- Матчери: `showsText(x)` (рівно раз), `showsText(x, times: 2)`, `showsText(x, times: null)` (хоч раз), `hidesText`, `showsTextContaining`, `hidesTextContaining`, `showsTooltip`, `hidesTooltip`, `isShown`, `isNotShown`. Невдача пише, у якому харнесі шукали і який текст там видно.
- Помилка пошуку — `HarnessFailure` з тим, що шукали, як і під чим, і що є натомість: «Не знайдено «кнопка» за ключем [<'doc-save'>] під «форма документа» (перший). (Тут є «кнопка»: 5, ключі: …)».
- Кожна дія чекає, доки кадр устоїться (`pumpAndSettle`). Якщо на екрані нескінченна анімація (спінер `BusyButton`, `BusyBar(busy: true)`, `LoadingIndicator`), на початку тесту — `HarnessSettle.framesOnly()`. Щоб подивитися, що дія почала, посеред руху (перехід сторінки, `PageTransitionHarness`), — `HarnessSettle.oneFrame()`: дія качає один кадр, далі тест сам качає час (`tester.pump(тривалість)`); `HarnessSettle.reset()` повертає `pumpAndSettle` у тому самому тесті.
- Клавіатура йде у фокус: `h.press(key)`, `h.ctrl(key)`, `h.shift(key)`, `h.alt(key)`, `h.chord([...], key)`, `h.typeText(t)` (як IME, замінює текст поля у фокусі), `h.typeKeys(t)` (події клавіш із символами — для таблиць, списків, полів-посилань; `TextField` їх як текст не приймає; кирилиця йде логічною клавішею свого місця на ЙЦУКЕН, `keyOfCharacter`). Одна клавіша з символом: `keys.pressCharacter(key, ch)`, без кадру — `keys.sendCharacter(key, ch)` (→ чи оброблено).
- Миша: `h.hover()` (наводить спільний вказівник тесту на центр компонента), `h.click()` (клік тим самим вказівником); натиск без очікування кадру — `h.tapWithoutSettle()`. Без очікування кадру: `keys.down`, `keys.up`, `keys.send` («3⏎» в одному кадрі).
- Палець і режим вводу: кожен натиск `WidgetTester` — дотик, але в тестах дотик режиму вводу застосунку не змінює (`InputModeScope.fingersSwitchMode` вимкнено в `test/flutter_test_config.dart` і `integration_test/support/live_app.dart`), тож `tap`, `doubleTap`, `longPress`, натиски бібліотечних харнесів лишають тест у режимі миші. Палець людини — `h.touch()`, `h.touchAndHold()` (`HarnessFinger.press`: застосунок переходить у `InputMode.touch`), миша — `h.hover()`, `h.click()` (назад у `pointer`). Режим — `app.harness(InputModeScopeHarness.kind).mode`. Розміри вікна: `pumpApp(…, window: WindowSize.phone)` (`phoneLandscape`, `tablet`, `tabletLandscape`).
- Іменовані клавіші програми (`h.keys.…`): `enter`, `escape`, `tab`, `shiftTab`, `arrowUp/Down/Left/Right`, `home`, `end`, `pageUp/Down`, `edit` (F2), `insertRow` (Ins), `copyRow` (F9), `deleteRow` (Del), `openPicker` (F4), `clear` (Shift+F4), `openItem` (Ctrl+Shift+F4), `openList` (Alt+↓), `save` (Ctrl+S), `submit` / `post` (Ctrl+Enter), `unpost` (Ctrl+Shift+Enter), `printForm` (Ctrl+P), `palette` (Ctrl+K), `help` (F1), `refresh` (Ctrl+Shift+F5), `nextTab` / `previousTab` (Ctrl+PgDn / PgUp), `moveRowUp/Down` (Ctrl+↑/↓), `togglePostings` (Ctrl+Shift+D), `sortMenu` (Ctrl+F6), `firstCommand` (Alt+F), `history` (Ctrl+H), `section(n)` (Alt+n).
- Текстове поле фіксує значення не з події Enter, а з дії введення: `field.commit()` / `commitText(t)` (у тесті це `testTextInput.receiveAction`).

## Харнес сторінки поруч із тестом

Сторінка чи діалог фічі отримує харнес у дзеркальній папці `test/features/<фіча>/<сторінка>/<сторінка>_harness.dart`; тест сторінки — `<сторінка>_test.dart` поруч. Назва класу — `<Віджет>Harness` (`VatRegistryPageHarness` для `VatRegistryPage`), вид — `static const kind`. Харнес складається з харнесів бібліотеки; сирі finder-и — лише тут.

```dart
// test/features/vat/vat_page/vat_registry_harness.dart (приклад)
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/vat/vat_registry_page.dart';

import '../../../harness_core/harness.dart';

class VatRegistryPageHarness extends Harness {
  VatRegistryPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VatRegistryPageHarness>(
    'реєстр податкових накладних', // назва в повідомленнях про помилку
    _isPage,
    VatRegistryPageHarness.new,
  );

  static bool _isPage(Widget w) => w is VatRegistryPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);
  DenseTableHarness get table => first(DenseTableHarness.kind);
  ButtonHarness get exportButton => button(const Key('vat-export'));
  StatusPillHarness statusOf(int row) =>
      table.row(row).first(StatusPillHarness.kind);

  /// Вивантаження: діалог з'являється в overlay — шукаємо його на екрані.
  Future<AppDialogHarness> export() async {
    await exportButton.tap();
    return screen.dialog;
  }
}
```

```dart
// test/features/vat/vat_page/vat_registry_test.dart
final app = await pumpApp(tester, rpc, location: '/vat/registry');
final page = app.harness(VatRegistryPageHarness.kind);
expect(page.table.columnTexts('Номер'), ['1', '2']);
```

Частина без ключа й без власного типу (рядок структури, пункт списку) — `HarnessKind<WidgetHarness>` з предикатом у самому харнесі, як `DocumentPanelsHarness.relatedLines`. Свій пошук з підказкою — `child(kind, finder, 'як знайдено')` і `setAbsentHint(finder, () => '(Є: …)')`.

## Старий шаблон → виклик харнеса

| Було | Стало |
|---|---|
| `expect(find.text(x), findsOneWidget)` | точніше — `expect(form.field('counterparty').text, x)`, `expect(grid.cell(0, 'Сума').text, x)`; або `expect(screen, showsText(x))` |
| `findsNothing` / `findsWidgets` / `findsNWidgets(n)` | `hidesText(x)` / `showsText(x, times: null)` / `showsText(x, times: n)`; для компонента — `isNotShown` |
| `find.textContaining(x)` | `showsTextContaining(x)` |
| `find.descendant(of: A, matching: find.text(x))` | `expect(aHarness, showsText(x))` |
| `find.byTooltip(t)`, `findsOneWidget` | `expect(h, showsTooltip(t))` (знаходить і підказки поза деревом семантики; сирий пошук — `tooltipFinder(t)`, не `find.byTooltip`); помилка клітинки — `grid.cellError(r, 'Колонка')` |
| `tester.tap(find.byKey(k))` | `form.saveButton.tap()`; загалом `screen.button(k).tap()` або `screen.byKey(XHarness.kind, k).tap()` |
| `tester.tap(find.byTooltip(t))` | `h.buttonWithTooltip(t).tap()`; у полі — `field.button(t).tap()` |
| `tester.tap(find.text('Скасувати' / 'Закрити без запису' / 'Позначити' / 'Повторити'))` | `screen.dialog.dismiss()` / `screen.unsavedDialog(prefix: …).discard()` / `screen.confirmDialog.confirm()` / `form.loadError.retry()` |
| `find.byKey(k), findsOneWidget` | `expect(screen.byKey(XHarness.kind, k), isShown)` |
| `_cell('2,000')` (текст у таблиці) | `grid.cell(0, 'Кількість')` → `.text`, `.tap()`; `grid.select(0, 'Кількість')` |
| `_typeCell(tester, t)` | `grid.typeCell(t)` (F2, текст, Enter) |
| `_grid(tester).selection` / `tester.state<…>` | `grid.currentCell`, `grid.isEditing`, `table.selectedIndex` |
| `_ctrl(tester, LogicalKeyboardKey.keyS)` | `form.save()`, `keys.save()`; будь-яке — `keys.ctrl(LogicalKeyboardKey.keyX)` |
| `_key(tester, k)` / `sendKeyEvent(k)` + `pumpAndSettle` | `keys.press(k)` або іменована: `keys.insertRow()`, `keys.openPicker()`, `keys.enter()` |
| `sendKeyEvent` без кадру між клавішами | `keys.send(k)`; символи в одному кадрі — `keys.typeKeys(t, settle: false)` |
| `sendKeyDownEvent(ctrl)` … `sendKeyUpEvent(ctrl)` | `keys.chord([LogicalKeyboardKey.controlLeft], k)` |
| `tester.enterText(find.byKey(k), t)` | `screen.byKey(TextFieldHarness.kind, k).enterText(t)`; поле форми — `form.field('name').enterText(t)` |
| `find.widgetWithText(TextField, 'Коментар')` | `form.field('comment')` або `screen.textField('Коментар')` |
| `testTextInput.receiveAction(TextInputAction.done)` | `field.commit()` |
| `_search(tester, t)` (enterText + pump 600 мс) | `picker.search(t)`, `list.search(t)` |
| `tester.widget<Text>(find.byKey(k)).data` | `screen.byKey(WidgetHarness.kind, k).value`; підсумок документа — `form.total('total')` |
| `tester.widget<Text>(…).style` | `h.textStyle` |
| `tester.widget<FilledButton>(…).onPressed == null` | `button.isEnabled` |
| `tester.getSize(f)` / `getRect` / `getTopLeft` | `h.size`, `h.rect`, `h.rect.topLeft`; кнопка Material — `button.buttonSize` |
| `find.byType(Dialog), findsNothing` | `expect(screen.dialogCount, 0)` |
| `tester.element(find.byType(Scaffold))` (контекст) | `screen.first(WidgetHarness.ofType<Scaffold>()).element` |
| `FocusManager.instance.primaryFocus …` | `h.hasFocus` |
| вимірювання тексту (`RenderParagraph`, `RenderEditable`) | `h.fontSizes`, `h.lineHeights`, `h.valueLineRect()` (`TextMetrics`) |

## Пастки

- Суми форматуються з нерозривним пробілом: `'1 440,00'`, а не `'1 440,00'`.
- `DenseTable` і `TableSectionGrid` будують лише видимі рядки: `row(i)` поза екраном не знайдеться; дані всіх рядків — `columnTexts`.
- `typeKeys` не вводить текст у `TextField` (лише IME): для поля — `enterText` / `typeText`.
- Харнес, отриманий через `all(...)`, указує на позицію: після вилучення рядка `all` треба викликати знову.
