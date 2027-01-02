// Made by tool/ui_icons.py: change the drawings there.
import 'package:flutter/widgets.dart';

/// The icons of virno, drawn for it by the rules of its brand book (`docs/brand/`): one
/// line of 2 on a grid of 24 with flat ends and eased corners. An icon with a body has a
/// second layer, the light that falls on it at the angle of the check mark ([lightOf]); a
/// place of the program shows both (`DuoIcon`), a button the line alone.
///
/// [check] is the check mark of the logo and says one thing: checked, it agrees. It is
/// never put in a frame and never marks a choice; a choice has the plain [tick].
///
/// The only icons of the interface: `icons_style_test.dart` lets no icon of Material into
/// the code of the client.
abstract final class DsIcons {
  static const String _font = 'VirnoIcons';

  /// Додати.
  static const add = IconData(0xe000, fontFamily: _font);

  /// Прибрати.
  static const remove = IconData(0xe001, fontFamily: _font);

  /// Закрити, очистити.
  static const close = IconData(0xe002, fontFamily: _font);

  /// Галочка логотипа: звірено, усе сходиться.
  static const check = IconData(0xe003, fontFamily: _font);

  /// Вибрано.
  static const tick = IconData(0xe004, fontFamily: _font);

  /// Перелік, який треба пройти.
  static const checks = IconData(0xe005, fontFamily: _font);

  /// Додати до переліку.
  static const listAdd = IconData(0xe006, fontFamily: _font);

  /// Назад на крок.
  static const chevronLeft = IconData(0xe007, fontFamily: _font);

  /// Далі.
  static const chevronRight = IconData(0xe008, fontFamily: _font);

  /// Згорнути.
  static const chevronUp = IconData(0xe009, fontFamily: _font);

  /// Розгорнути.
  static const chevronDown = IconData(0xe00a, fontFamily: _font);

  /// Відкрити перелік.
  static const caretDown = IconData(0xe00b, fontFamily: _font);

  /// Згорнути перелік.
  static const caretUp = IconData(0xe00c, fontFamily: _font);

  /// Назад.
  static const arrowLeft = IconData(0xe00d, fontFamily: _font);

  /// Перейти.
  static const arrowRight = IconData(0xe00e, fontFamily: _font);

  /// Вище.
  static const arrowUp = IconData(0xe00f, fontFamily: _font);

  /// Нижче.
  static const arrowDown = IconData(0xe010, fontFamily: _font);

  /// Гроші йдуть від нас.
  static const outgoing = IconData(0xe011, fontFamily: _font);

  /// Гроші йдуть до нас.
  static const incoming = IconData(0xe012, fontFamily: _font);

  /// Відкрити окремо.
  static const open = IconData(0xe013, fontFamily: _font);

  /// Оновити.
  static const refresh = IconData(0xe014, fontFamily: _font);

  /// Обмін триває.
  static const sync = IconData(0xe015, fontFamily: _font);

  /// Обмін не вдався.
  static const syncProblem = IconData(0xe016, fontFamily: _font);

  /// Скасувати дію.
  static const undo = IconData(0xe017, fontFamily: _font);

  /// Повернути початкове.
  static const reset = IconData(0xe018, fontFamily: _font);

  /// Пошук.
  static const search = IconData(0xe019, fontFamily: _font);

  /// Нічого не знайдено.
  static const searchOff = IconData(0xe01a, fontFamily: _font);

  /// Відбір.
  static const filter = IconData(0xe01b, fontFamily: _font);

  /// Зняти відбір.
  static const filterOff = IconData(0xe01c, fontFamily: _font);

  /// Порядок рядків.
  static const sort = IconData(0xe01d, fontFamily: _font);

  /// Налаштувати показ.
  static const sliders = IconData(0xe01e, fontFamily: _font);

  /// Налаштування.
  static const settings = IconData(0xe01f, fontFamily: _font);

  /// Ще дії.
  static const moreVertical = IconData(0xe020, fontFamily: _font);

  /// Ще.
  static const more = IconData(0xe021, fontFamily: _font);

  /// Розділи.
  static const menu = IconData(0xe022, fontFamily: _font);

  /// Розгорнути все.
  static const expandAll = IconData(0xe023, fontFamily: _font);

  /// Згорнути все.
  static const collapseAll = IconData(0xe024, fontFamily: _font);

  /// Копіювати.
  static const copy = IconData(0xe025, fontFamily: _font);

  /// Вставити.
  static const paste = IconData(0xe026, fontFamily: _font);

  /// Скопіювати й вставити далі.
  static const pasteInto = IconData(0xe027, fontFamily: _font);

  /// Змінити.
  static const edit = IconData(0xe028, fontFamily: _font);

  /// Заповнити.
  static const write = IconData(0xe029, fontFamily: _font);

  /// Підписати.
  static const sign = IconData(0xe02a, fontFamily: _font);

  /// Вилучити.
  static const delete = IconData(0xe02b, fontFamily: _font);

  /// Повернути вилучене.
  static const restore = IconData(0xe02c, fontFamily: _font);

  /// Записати.
  static const save = IconData(0xe02d, fontFamily: _font);

  /// Друк.
  static const print = IconData(0xe02e, fontFamily: _font);

  /// Завантажити.
  static const download = IconData(0xe02f, fontFamily: _font);

  /// Завантажено.
  static const downloaded = IconData(0xe030, fontFamily: _font);

  /// Вивантажити.
  static const upload = IconData(0xe031, fontFamily: _font);

  /// Поділитися.
  static const share = IconData(0xe032, fontFamily: _font);

  /// Посилання.
  static const link = IconData(0xe033, fontFamily: _font);

  /// Без посилання.
  static const linkOff = IconData(0xe034, fontFamily: _font);

  /// Вкладення.
  static const attach = IconData(0xe035, fontFamily: _font);

  /// Надіслати.
  static const send = IconData(0xe036, fontFamily: _font);

  /// Вийти.
  static const logOut = IconData(0xe037, fontFamily: _font);

  /// Увійти.
  static const logIn = IconData(0xe038, fontFamily: _font);

  /// Почати.
  static const play = IconData(0xe039, fontFamily: _font);

  /// Обробка.
  static const run = IconData(0xe03a, fontFamily: _font);

  /// Призупинено.
  static const pause = IconData(0xe03b, fontFamily: _font);

  /// Пропустити.
  static const skip = IconData(0xe03c, fontFamily: _font);

  /// Ввести на підставі.
  static const basedOn = IconData(0xe03d, fontFamily: _font);

  /// Порівняти.
  static const compare = IconData(0xe03e, fontFamily: _font);

  /// Різниця.
  static const difference = IconData(0xe03f, fontFamily: _font);

  /// Заборонено.
  static const block = IconData(0xe040, fontFamily: _font);

  /// Закріпити.
  static const pin = IconData(0xe041, fontFamily: _font);

  /// Закріплено.
  static const pinned = IconData(0xe042, fontFamily: _font);

  /// Додати до обраних.
  static const star = IconData(0xe043, fontFamily: _font);

  /// В обраних.
  static const starred = IconData(0xe044, fontFamily: _font);

  /// Закладка.
  static const bookmark = IconData(0xe045, fontFamily: _font);

  /// Додати закладку.
  static const bookmarkAdd = IconData(0xe046, fontFamily: _font);

  /// Закладки.
  static const bookmarks = IconData(0xe047, fontFamily: _font);

  /// Показати.
  static const show = IconData(0xe048, fontFamily: _font);

  /// Сховати.
  static const hide = IconData(0xe049, fontFamily: _font);

  /// Закрито.
  static const lock = IconData(0xe04a, fontFamily: _font);

  /// Відкрито.
  static const lockOpen = IconData(0xe04b, fontFamily: _font);

  /// Дата заборони змін.
  static const lockTime = IconData(0xe04c, fontFamily: _font);

  /// Ключ доступу.
  static const key = IconData(0xe04d, fontFamily: _font);

  /// Ключ відкликано.
  static const keyOff = IconData(0xe04e, fontFamily: _font);

  /// Пароль.
  static const password = IconData(0xe04f, fontFamily: _font);

  /// Права доступу.
  static const shield = IconData(0xe050, fontFamily: _font);

  /// Захищено.
  static const shieldOk = IconData(0xe051, fontFamily: _font);

  /// Помилка.
  static const error = IconData(0xe052, fontFamily: _font);

  /// Застереження.
  static const warning = IconData(0xe053, fontFamily: _font);

  /// Довідка про поле.
  static const info = IconData(0xe054, fontFamily: _font);

  /// Можливості програми.
  static const help = IconData(0xe055, fontFamily: _font);

  /// Не визначено.
  static const question = IconData(0xe056, fontFamily: _font);

  /// Підказка.
  static const idea = IconData(0xe057, fontFamily: _font);

  /// Очікує.
  static const pending = IconData(0xe058, fontFamily: _font);

  /// Триває.
  static const hourglass = IconData(0xe059, fontFamily: _font);

  /// Строк.
  static const clock = IconData(0xe05a, fontFamily: _font);

  /// Журнал змін.
  static const history = IconData(0xe05b, fontFamily: _font);

  /// Новий випуск.
  static const newRelease = IconData(0xe05c, fontFamily: _font);

  /// Немає зв'язку.
  static const offline = IconData(0xe05d, fontFamily: _font);

  /// Повідомити про проблему.
  static const bug = IconData(0xe05e, fontFamily: _font);

  /// Заповнити самій програмі.
  static const magic = IconData(0xe05f, fontFamily: _font);

  /// Помічник ШІ.
  static const robot = IconData(0xe060, fontFamily: _font);

  /// Команда.
  static const bolt = IconData(0xe061, fontFamily: _font);

  /// Віха.
  static const flag = IconData(0xe062, fontFamily: _font);

  /// За законом, за політикою.
  static const scales = IconData(0xe063, fontFamily: _font);

  /// Зареєстровано.
  static const stamp = IconData(0xe064, fontFamily: _font);

  /// Документ.
  static const doc = IconData(0xe065, fontFamily: _font);

  /// Файл.
  static const docBlank = IconData(0xe066, fontFamily: _font);

  /// Проведений документ.
  static const docPosted = IconData(0xe067, fontFamily: _font);

  /// Позначено на вилучення.
  static const docDeleted = IconData(0xe068, fontFamily: _font);

  /// Новий документ.
  static const docAdd = IconData(0xe069, fontFamily: _font);

  /// Знайти в документі.
  static const docSearch = IconData(0xe06a, fontFamily: _font);

  /// Відкрити файл.
  static const docOpen = IconData(0xe06b, fontFamily: _font);

  /// Записати як PDF.
  static const docDown = IconData(0xe06c, fontFamily: _font);

  /// Книжкова сторінка.
  static const docPortrait = IconData(0xe06d, fontFamily: _font);

  /// Альбомна сторінка.
  static const docLandscape = IconData(0xe06e, fontFamily: _font);

  /// Чек, накладна.
  static const receipt = IconData(0xe06f, fontFamily: _font);

  /// ПДВ.
  static const percentDoc = IconData(0xe070, fontFamily: _font);

  /// Журнал документів.
  static const journal = IconData(0xe071, fontFamily: _font);

  /// Таблиця.
  static const table = IconData(0xe072, fontFamily: _font);

  /// Рядки.
  static const rows = IconData(0xe073, fontFamily: _font);

  /// Склад стовпців.
  static const columns = IconData(0xe074, fontFamily: _font);

  /// Картки.
  static const cards = IconData(0xe075, fontFamily: _font);

  /// Плитки.
  static const tiles = IconData(0xe076, fontFamily: _font);

  /// Звіт.
  static const report = IconData(0xe077, fontFamily: _font);

  /// Звітність.
  static const chart = IconData(0xe078, fontFamily: _font);

  /// Дані JSON.
  static const braces = IconData(0xe079, fontFamily: _font);

  /// XML.
  static const code = IconData(0xe07a, fontFamily: _font);

  /// API.
  static const plug = IconData(0xe07b, fontFamily: _font);

  /// Структура.
  static const tree = IconData(0xe07c, fontFamily: _font);

  /// Зміст.
  static const contents = IconData(0xe07d, fontFamily: _font);

  /// Довідник.
  static const book = IconData(0xe07e, fontFamily: _font);

  /// Довідники.
  static const cardIndex = IconData(0xe07f, fontFamily: _font);

  /// Тека.
  static const folder = IconData(0xe080, fontFamily: _font);

  /// Відкрита тека.
  static const folderOpen = IconData(0xe081, fontFamily: _font);

  /// Нова тека.
  static const folderAdd = IconData(0xe082, fontFamily: _font);

  /// Архів.
  static const archive = IconData(0xe083, fontFamily: _font);

  /// Вхідні.
  static const inbox = IconData(0xe084, fontFamily: _font);

  /// Ще не подано.
  static const outbox = IconData(0xe085, fontFamily: _font);

  /// Зображення.
  static const image = IconData(0xe086, fontFamily: _font);

  /// Нотатка.
  static const note = IconData(0xe087, fontFamily: _font);

  /// Питання.
  static const chat = IconData(0xe088, fontFamily: _font);

  /// Лист.
  static const mail = IconData(0xe089, fontFamily: _font);

  /// Дата.
  static const calendar = IconData(0xe08a, fontFamily: _font);

  /// Робочий період.
  static const calendarMonth = IconData(0xe08b, fontFamily: _font);

  /// Період.
  static const calendarRange = IconData(0xe08c, fontFamily: _font);

  /// Сьогодні.
  static const calendarDay = IconData(0xe08d, fontFamily: _font);

  /// Період закрито.
  static const calendarOk = IconData(0xe08e, fontFamily: _font);

  /// Не цього періоду.
  static const calendarOff = IconData(0xe08f, fontFamily: _font);

  /// Змінити період.
  static const calendarEdit = IconData(0xe090, fontFamily: _font);

  /// Головне.
  static const home = IconData(0xe091, fontFamily: _font);

  /// Продаж.
  static const tag = IconData(0xe092, fontFamily: _font);

  /// Закупівля.
  static const basket = IconData(0xe093, fontFamily: _font);

  /// Склад.
  static const box = IconData(0xe094, fontFamily: _font);

  /// Банк і каса.
  static const bank = IconData(0xe095, fontFamily: _font);

  /// Гроші.
  static const wallet = IconData(0xe096, fontFamily: _font);

  /// Зарплата.
  static const banknote = IconData(0xe097, fontFamily: _font);

  /// Кошти.
  static const coins = IconData(0xe098, fontFamily: _font);

  /// Курси валют.
  static const exchange = IconData(0xe099, fontFamily: _font);

  /// Валюта.
  static const euro = IconData(0xe09a, fontFamily: _font);

  /// Виробництво.
  static const factory = IconData(0xe09b, fontFamily: _font);

  /// Організація.
  static const company = IconData(0xe09c, fontFamily: _font);

  /// Організацію не вибрано.
  static const companyOff = IconData(0xe09d, fontFamily: _font);

  /// Нова організація.
  static const companyAdd = IconData(0xe09e, fontFamily: _font);

  /// Кадри.
  static const badge = IconData(0xe09f, fontFamily: _font);

  /// Користувач.
  static const person = IconData(0xe0a0, fontFamily: _font);

  /// Новий користувач.
  static const personAdd = IconData(0xe0a1, fontFamily: _font);

  /// Підтверджено особою.
  static const personOk = IconData(0xe0a2, fontFamily: _font);

  /// Користувачі.
  static const people = IconData(0xe0a3, fontFamily: _font);

  /// Робоче місце.
  static const briefcase = IconData(0xe0a4, fontFamily: _font);

  /// Відпустка.
  static const umbrella = IconData(0xe0a5, fontFamily: _font);

  /// Пальне.
  static const fuel = IconData(0xe0a6, fontFamily: _font);

  /// Каса.
  static const till = IconData(0xe0a7, fontFamily: _font);

  /// Місцеві податки.
  static const mapPin = IconData(0xe0a8, fontFamily: _font);

  /// Навчання.
  static const school = IconData(0xe0a9, fontFamily: _font);

  /// Розрахувати.
  static const calculator = IconData(0xe0aa, fontFamily: _font);

  /// Ліміт.
  static const gauge = IconData(0xe0ab, fontFamily: _font);

  /// Тема оформлення.
  static const theme = IconData(0xe0ac, fontFamily: _font);

  /// Клавіші.
  static const keyboard = IconData(0xe0ad, fontFamily: _font);

  /// База.
  static const database = IconData(0xe0ae, fontFamily: _font);

  /// Сервер.
  static const server = IconData(0xe0af, fontFamily: _font);

  /// Мережа.
  static const network = IconData(0xe0b0, fontFamily: _font);

  /// Модуль.
  static const module = IconData(0xe0b1, fontFamily: _font);

  /// Не позначено.
  static const boxOff = IconData(0xe0b2, fontFamily: _font);

  /// Позначено.
  static const boxOn = IconData(0xe0b3, fontFamily: _font);

  /// Позначено частково.
  static const boxPart = IconData(0xe0b4, fontFamily: _font);

  /// Кружок.
  static const circle = IconData(0xe0b5, fontFamily: _font);

  /// Вибрано один.
  static const circleOn = IconData(0xe0b6, fontFamily: _font);

  /// Крапка.
  static const disc = IconData(0xe0b7, fontFamily: _font);

  /// Прямокутник.
  static const square = IconData(0xe0b8, fontFamily: _font);

  /// Диктувати.
  static const mic = IconData(0xe0b9, fontFamily: _font);

  /// Згорнути чи розгорнути меню.
  static const sideMenu = IconData(0xe0ba, fontFamily: _font);

  /// Every icon by its name.
  static const all = <String, IconData>{
    'add': add,
    'remove': remove,
    'close': close,
    'check': check,
    'tick': tick,
    'checks': checks,
    'listAdd': listAdd,
    'chevronLeft': chevronLeft,
    'chevronRight': chevronRight,
    'chevronUp': chevronUp,
    'chevronDown': chevronDown,
    'caretDown': caretDown,
    'caretUp': caretUp,
    'arrowLeft': arrowLeft,
    'arrowRight': arrowRight,
    'arrowUp': arrowUp,
    'arrowDown': arrowDown,
    'outgoing': outgoing,
    'incoming': incoming,
    'open': open,
    'refresh': refresh,
    'sync': sync,
    'syncProblem': syncProblem,
    'undo': undo,
    'reset': reset,
    'search': search,
    'searchOff': searchOff,
    'filter': filter,
    'filterOff': filterOff,
    'sort': sort,
    'sliders': sliders,
    'settings': settings,
    'moreVertical': moreVertical,
    'more': more,
    'menu': menu,
    'expandAll': expandAll,
    'collapseAll': collapseAll,
    'copy': copy,
    'paste': paste,
    'pasteInto': pasteInto,
    'edit': edit,
    'write': write,
    'sign': sign,
    'delete': delete,
    'restore': restore,
    'save': save,
    'print': print,
    'download': download,
    'downloaded': downloaded,
    'upload': upload,
    'share': share,
    'link': link,
    'linkOff': linkOff,
    'attach': attach,
    'send': send,
    'logOut': logOut,
    'logIn': logIn,
    'play': play,
    'run': run,
    'pause': pause,
    'skip': skip,
    'basedOn': basedOn,
    'compare': compare,
    'difference': difference,
    'block': block,
    'pin': pin,
    'pinned': pinned,
    'star': star,
    'starred': starred,
    'bookmark': bookmark,
    'bookmarkAdd': bookmarkAdd,
    'bookmarks': bookmarks,
    'show': show,
    'hide': hide,
    'lock': lock,
    'lockOpen': lockOpen,
    'lockTime': lockTime,
    'key': key,
    'keyOff': keyOff,
    'password': password,
    'shield': shield,
    'shieldOk': shieldOk,
    'error': error,
    'warning': warning,
    'info': info,
    'help': help,
    'question': question,
    'idea': idea,
    'pending': pending,
    'hourglass': hourglass,
    'clock': clock,
    'history': history,
    'newRelease': newRelease,
    'offline': offline,
    'bug': bug,
    'magic': magic,
    'robot': robot,
    'bolt': bolt,
    'flag': flag,
    'scales': scales,
    'stamp': stamp,
    'doc': doc,
    'docBlank': docBlank,
    'docPosted': docPosted,
    'docDeleted': docDeleted,
    'docAdd': docAdd,
    'docSearch': docSearch,
    'docOpen': docOpen,
    'docDown': docDown,
    'docPortrait': docPortrait,
    'docLandscape': docLandscape,
    'receipt': receipt,
    'percentDoc': percentDoc,
    'journal': journal,
    'table': table,
    'rows': rows,
    'columns': columns,
    'cards': cards,
    'tiles': tiles,
    'report': report,
    'chart': chart,
    'braces': braces,
    'code': code,
    'plug': plug,
    'tree': tree,
    'contents': contents,
    'book': book,
    'cardIndex': cardIndex,
    'folder': folder,
    'folderOpen': folderOpen,
    'folderAdd': folderAdd,
    'archive': archive,
    'inbox': inbox,
    'outbox': outbox,
    'image': image,
    'note': note,
    'chat': chat,
    'mail': mail,
    'calendar': calendar,
    'calendarMonth': calendarMonth,
    'calendarRange': calendarRange,
    'calendarDay': calendarDay,
    'calendarOk': calendarOk,
    'calendarOff': calendarOff,
    'calendarEdit': calendarEdit,
    'home': home,
    'tag': tag,
    'basket': basket,
    'box': box,
    'bank': bank,
    'wallet': wallet,
    'banknote': banknote,
    'coins': coins,
    'exchange': exchange,
    'euro': euro,
    'factory': factory,
    'company': company,
    'companyOff': companyOff,
    'companyAdd': companyAdd,
    'badge': badge,
    'person': person,
    'personAdd': personAdd,
    'personOk': personOk,
    'people': people,
    'briefcase': briefcase,
    'umbrella': umbrella,
    'fuel': fuel,
    'till': till,
    'mapPin': mapPin,
    'school': school,
    'calculator': calculator,
    'gauge': gauge,
    'theme': theme,
    'keyboard': keyboard,
    'database': database,
    'server': server,
    'network': network,
    'module': module,
    'boxOff': boxOff,
    'boxOn': boxOn,
    'boxPart': boxPart,
    'circle': circle,
    'circleOn': circleOn,
    'disc': disc,
    'square': square,
    'mic': mic,
    'sideMenu': sideMenu,
  };

  /// The light of [icon], the layer under its line; `null` for an icon without a body.
  static IconData? lightOf(IconData icon) =>
      icon.fontFamily == _font ? _lights[icon.codePoint] : null;

  static const _lights = <int, IconData>{
    0xe019: IconData(0xe819, fontFamily: _font),
    0xe01a: IconData(0xe81a, fontFamily: _font),
    0xe01b: IconData(0xe81b, fontFamily: _font),
    0xe01f: IconData(0xe81f, fontFamily: _font),
    0xe025: IconData(0xe825, fontFamily: _font),
    0xe026: IconData(0xe826, fontFamily: _font),
    0xe027: IconData(0xe827, fontFamily: _font),
    0xe028: IconData(0xe828, fontFamily: _font),
    0xe029: IconData(0xe829, fontFamily: _font),
    0xe02a: IconData(0xe82a, fontFamily: _font),
    0xe02b: IconData(0xe82b, fontFamily: _font),
    0xe02c: IconData(0xe82c, fontFamily: _font),
    0xe02d: IconData(0xe82d, fontFamily: _font),
    0xe02e: IconData(0xe82e, fontFamily: _font),
    0xe036: IconData(0xe836, fontFamily: _font),
    0xe039: IconData(0xe839, fontFamily: _font),
    0xe03a: IconData(0xe83a, fontFamily: _font),
    0xe03c: IconData(0xe83c, fontFamily: _font),
    0xe03f: IconData(0xe83f, fontFamily: _font),
    0xe040: IconData(0xe840, fontFamily: _font),
    0xe041: IconData(0xe841, fontFamily: _font),
    0xe043: IconData(0xe843, fontFamily: _font),
    0xe045: IconData(0xe845, fontFamily: _font),
    0xe046: IconData(0xe846, fontFamily: _font),
    0xe047: IconData(0xe847, fontFamily: _font),
    0xe048: IconData(0xe848, fontFamily: _font),
    0xe049: IconData(0xe849, fontFamily: _font),
    0xe04a: IconData(0xe84a, fontFamily: _font),
    0xe04b: IconData(0xe84b, fontFamily: _font),
    0xe04c: IconData(0xe84c, fontFamily: _font),
    0xe04d: IconData(0xe84d, fontFamily: _font),
    0xe04e: IconData(0xe84e, fontFamily: _font),
    0xe04f: IconData(0xe84f, fontFamily: _font),
    0xe050: IconData(0xe850, fontFamily: _font),
    0xe051: IconData(0xe851, fontFamily: _font),
    0xe052: IconData(0xe852, fontFamily: _font),
    0xe053: IconData(0xe853, fontFamily: _font),
    0xe054: IconData(0xe854, fontFamily: _font),
    0xe055: IconData(0xe855, fontFamily: _font),
    0xe057: IconData(0xe857, fontFamily: _font),
    0xe058: IconData(0xe858, fontFamily: _font),
    0xe059: IconData(0xe859, fontFamily: _font),
    0xe05a: IconData(0xe85a, fontFamily: _font),
    0xe05c: IconData(0xe85c, fontFamily: _font),
    0xe05d: IconData(0xe85d, fontFamily: _font),
    0xe05e: IconData(0xe85e, fontFamily: _font),
    0xe05f: IconData(0xe85f, fontFamily: _font),
    0xe060: IconData(0xe860, fontFamily: _font),
    0xe061: IconData(0xe861, fontFamily: _font),
    0xe062: IconData(0xe862, fontFamily: _font),
    0xe063: IconData(0xe863, fontFamily: _font),
    0xe064: IconData(0xe864, fontFamily: _font),
    0xe065: IconData(0xe865, fontFamily: _font),
    0xe066: IconData(0xe866, fontFamily: _font),
    0xe068: IconData(0xe868, fontFamily: _font),
    0xe069: IconData(0xe869, fontFamily: _font),
    0xe06a: IconData(0xe86a, fontFamily: _font),
    0xe06b: IconData(0xe86b, fontFamily: _font),
    0xe06c: IconData(0xe86c, fontFamily: _font),
    0xe06d: IconData(0xe86d, fontFamily: _font),
    0xe06e: IconData(0xe86e, fontFamily: _font),
    0xe06f: IconData(0xe86f, fontFamily: _font),
    0xe070: IconData(0xe870, fontFamily: _font),
    0xe071: IconData(0xe871, fontFamily: _font),
    0xe072: IconData(0xe872, fontFamily: _font),
    0xe073: IconData(0xe873, fontFamily: _font),
    0xe074: IconData(0xe874, fontFamily: _font),
    0xe075: IconData(0xe875, fontFamily: _font),
    0xe076: IconData(0xe876, fontFamily: _font),
    0xe077: IconData(0xe877, fontFamily: _font),
    0xe078: IconData(0xe878, fontFamily: _font),
    0xe07b: IconData(0xe87b, fontFamily: _font),
    0xe07c: IconData(0xe87c, fontFamily: _font),
    0xe07e: IconData(0xe87e, fontFamily: _font),
    0xe07f: IconData(0xe87f, fontFamily: _font),
    0xe080: IconData(0xe880, fontFamily: _font),
    0xe081: IconData(0xe881, fontFamily: _font),
    0xe082: IconData(0xe882, fontFamily: _font),
    0xe083: IconData(0xe883, fontFamily: _font),
    0xe084: IconData(0xe884, fontFamily: _font),
    0xe085: IconData(0xe885, fontFamily: _font),
    0xe086: IconData(0xe886, fontFamily: _font),
    0xe087: IconData(0xe887, fontFamily: _font),
    0xe088: IconData(0xe888, fontFamily: _font),
    0xe089: IconData(0xe889, fontFamily: _font),
    0xe08a: IconData(0xe88a, fontFamily: _font),
    0xe08b: IconData(0xe88b, fontFamily: _font),
    0xe08c: IconData(0xe88c, fontFamily: _font),
    0xe08d: IconData(0xe88d, fontFamily: _font),
    0xe08e: IconData(0xe88e, fontFamily: _font),
    0xe08f: IconData(0xe88f, fontFamily: _font),
    0xe090: IconData(0xe890, fontFamily: _font),
    0xe091: IconData(0xe891, fontFamily: _font),
    0xe092: IconData(0xe892, fontFamily: _font),
    0xe093: IconData(0xe893, fontFamily: _font),
    0xe094: IconData(0xe894, fontFamily: _font),
    0xe095: IconData(0xe895, fontFamily: _font),
    0xe096: IconData(0xe896, fontFamily: _font),
    0xe097: IconData(0xe897, fontFamily: _font),
    0xe098: IconData(0xe898, fontFamily: _font),
    0xe09a: IconData(0xe89a, fontFamily: _font),
    0xe09b: IconData(0xe89b, fontFamily: _font),
    0xe09c: IconData(0xe89c, fontFamily: _font),
    0xe09d: IconData(0xe89d, fontFamily: _font),
    0xe09e: IconData(0xe89e, fontFamily: _font),
    0xe09f: IconData(0xe89f, fontFamily: _font),
    0xe0a0: IconData(0xe8a0, fontFamily: _font),
    0xe0a1: IconData(0xe8a1, fontFamily: _font),
    0xe0a2: IconData(0xe8a2, fontFamily: _font),
    0xe0a3: IconData(0xe8a3, fontFamily: _font),
    0xe0a4: IconData(0xe8a4, fontFamily: _font),
    0xe0a5: IconData(0xe8a5, fontFamily: _font),
    0xe0a6: IconData(0xe8a6, fontFamily: _font),
    0xe0a7: IconData(0xe8a7, fontFamily: _font),
    0xe0a8: IconData(0xe8a8, fontFamily: _font),
    0xe0a9: IconData(0xe8a9, fontFamily: _font),
    0xe0aa: IconData(0xe8aa, fontFamily: _font),
    0xe0ab: IconData(0xe8ab, fontFamily: _font),
    0xe0ac: IconData(0xe8ac, fontFamily: _font),
    0xe0ad: IconData(0xe8ad, fontFamily: _font),
    0xe0ae: IconData(0xe8ae, fontFamily: _font),
    0xe0af: IconData(0xe8af, fontFamily: _font),
    0xe0b0: IconData(0xe8b0, fontFamily: _font),
    0xe0b1: IconData(0xe8b1, fontFamily: _font),
    0xe0b2: IconData(0xe8b2, fontFamily: _font),
    0xe0b3: IconData(0xe8b3, fontFamily: _font),
    0xe0b4: IconData(0xe8b4, fontFamily: _font),
    0xe0b5: IconData(0xe8b5, fontFamily: _font),
    0xe0b6: IconData(0xe8b6, fontFamily: _font),
    0xe0b8: IconData(0xe8b8, fontFamily: _font),
    0xe0b9: IconData(0xe8b9, fontFamily: _font),
    0xe0ba: IconData(0xe8ba, fontFamily: _font),
  };
}
