# Екран-список

`ListBuilder<T>` — список з командами над рядками: ряд кнопок дій з відборами після них і таблиця `DenseTable` на решту місця.

Він сам:
- будує дії заново для рядка під курсором і одразу дає їх `ActionHost`, тож клавіша після стрілки діє на новий рядок;
- запускає дію з клавішею `AppCommands.open` на Enter, F2 і подвійний клік, а в режимі дотику — на один дотик;
- на правий клік чи довгий натиск пальцем виділяє рядок і відкриває меню його дій (`showActionMenu`);
- лишає старі рядки під час оновлення з тонкою лінією під заголовком таблиці (`DenseTable.reloading`; екран, що тримає рядки сам, передає `reloading`), показує помилку з «Повторити» й порожній стан;
- рядок, до якого людина повернулась після його картки, сторінка показує через `tableKey`: `DenseTableState.reveal` плавно прокручує його в поле зору й на мить підсвічує («щойно змінено»);
- сортує за колонками й пам'ятає сортування під `id` (за ним же таблиця має семантику `grid:<id>`).

## Приклад

```dart
final usersProvider = FutureProvider.autoDispose((ref) {
  reloadOnChanges(ref, (c) => c.entity == 'USER'); // перечитати на зміну
  return ref.watch(apiProvider).users();
});

ListBuilder<UserInfo>(
  id: 'admin.users',
  value: ref.watch(usersProvider),
  rowKey: (u) => u.id,
  columns: [GridColumn(label: 'Ім\'я', value: (u) => u.name, flex: 3)],
  actions: (u) => [
    AppAction(id: 'create', label: 'Створити', primary: true,
        shortcut: AppCommands.create, run: _create),
    AppAction(id: 'open', label: 'Змінити', shortcut: AppCommands.open,
        enabled: u != null, run: () => _edit(u!)),
  ],
)
```

Список, який сервер сортує й віддає сторінками, передає ще `sort`, `onSortChanged` і `footer` («Завантажити ще»).

## Чого тут не роблять

- Не тримають `_loading` / `_error` у віджеті й не слухають `changesProvider`: дані — `FutureProvider` з `reloadOnChanges`.
- Не ловлять Ins, F2, F9, Del власним `onKey`: це дії з `AppCommands`. `onKey` — лише для клавіш поза діями (Backspace — рівень вище в ієрархії).
- Не стилізують таблицю й не рахують її висоту: вигляд дає `DenseTable` і токени `DsGrid`.
- Таблицю без команд (панель документа, картку робочого столу) будують просто `DenseTable`, без `ListBuilder`.
