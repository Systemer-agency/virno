#!/usr/bin/env python3
"""Draws the icons of virno: the font `VirnoIcons` and the class `DsIcons` of its names.

    pip install fonttools skia-pathops
    python3 tool/ui_icons.py                     (from engine/app)

An icon is a drawing on a grid of 24 units (y goes down), described in `ICONS` as SVG path
data. The rules are those of the brand book (`docs/brand/`):

* one line of 2 with flat ends; the corners of a shape are eased by one radius, so a shape is soft
  and its line is exact; a dot is a small square of the same line;
* an icon that has a body has a second layer, the *light*: the body to the right of a slant drawn
  at the angle of the long stroke of the check mark, through its middle. In a button the icon is
  its line alone; a place of the program (a section, a block, an empty list) shows both layers in
  two colours (`DuoIcon`);
* the check mark of the logo is one icon, `check`, and stands for one thing: this was checked
  against something and agrees. It is never put in a frame. A choice, a list to go through or
  «everything is saved» has the plain `tick` of the same line.

A definition is a list of parts: path data is a line; `fill(…)` is a filled shape; `cut(…)` is a
line taken out of the shapes before it; `light(…)` is a body whose outline is not drawn, for the
light alone. The closed lines of an icon are its body without a word. The code point of an icon is
its place in the list; its light has the same place in the next plane (`LIGHT`).
"""
import math
from pathlib import Path

import pathops
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.recordingPen import RecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path

APP = Path(__file__).resolve().parent.parent
FONT = APP / "assets" / "fonts" / "VirnoIcons.ttf"
NAMES = APP / "lib" / "core" / "ui" / "ds" / "icons" / "ds_icons.dart"
# the check mark for small sizes, of the brand book
MARK = APP.parent.parent / "docs" / "brand" / "logos" / "virno" / "halochka-dribna.svg"

GRID, EM = 24, 960
FIRST = 0xE000
# the light of an icon stands this far from its line
LIGHT = 0x800
LINE = 2
# the radius a corner between two straight lines is eased by, in units of the grid
CORNER = 2.4
# of the long stroke of the check mark: how far it goes to the left while it goes one unit down
SLANT = 33.97 / 56.53
# the lines are drawn this many times larger: Skia rounds a small curve too roughly
FINE = 48


class fill(str):
    """Path data of a filled shape."""


class dot(fill):
    """A dot: a small square that keeps its corners."""


class cut(str):
    """Path data of a line taken out of the shapes before it."""


class light(str):
    """Path data of a body that is not outlined: only the light falls on it."""


class mark:
    """The check mark of the logo, [size] high, its box from [x], [y]."""

    def __init__(self, x, y, size):
        self.x, self.y, self.size = x, y, size


def sq(x, y, side=2.6):
    """A dot of the set: a square."""
    h = side / 2
    return dot(f"M{x - h} {y - h}H{x + h}V{y + h}H{x - h}Z")


def disc(x, y, r):
    return fill(circle(x, y, r))


def circle(x, y, r):
    return f"M{x - r} {y}A{r} {r} 0 1 1 {x + r} {y}A{r} {r} 0 1 1 {x - r} {y}Z"


def star(x, y, outer, inner):
    points = []
    for i in range(10):
        r = inner if i % 2 else outer
        a = math.radians(-90 + 36 * i)
        points.append(f"{x + r * math.cos(a):.3f} {y + r * math.sin(a):.3f}")
    return "M" + "L".join(points) + "Z"


SHEET = "M5 3H14L19 8V21H5Z"
PAGE = light("M5 3H19V21H5Z")
BOARD = "M3 4H21V20H3Z"
RING = circle(12, 12, 8.9)
MONTH = ("M4 5H20V21H4Z", "M8 2.5V7.5", "M16 2.5V7.5", "M4 10H20")
PLUS = ("M18 2.5V9.5", "M14.5 6H21.5")
CROSS = ("M15.5 3L21 8.5", "M21 3L15.5 8.5")
PEN_LOW = "M11.5 21V17.2L17.5 11.2L21.3 15L15.3 21Z"
BILL = "M5 3H19V21L15.5 18.4L12 21L8.5 18.4L5 21Z"
LOCK = "M4.5 10.5H19.5V21H4.5Z"
SHACKLE = "M8 10.5V7A4 4 0 0 1 16 7V10.5"
FORTH = ("M4.4 10A8 8 0 0 1 17.7 6.4", "M18.6 2.3V7.4H13.5")
BACK = ("M19.6 14A8 8 0 0 1 6.3 17.6", "M5.4 21.7V16.6H10.5")
RESET = ("M4 12A8 8 0 1 0 6.3 6.4", "M5.4 2.3V7.4H10.5")
SHIELD = "M12 2.7L20 5.6V12C20 16.6 17 19.7 12 21.6C7 19.7 4 16.6 4 12V5.6Z"
HOUSE = "M12 3H4V21H20V12H12Z"
WINDOWS = (sq(8, 8), sq(8, 12.5), sq(8, 17), sq(16, 16.5))
FOLDER = "M3 20V4H10L12 7H21V20Z"

# name: (what it says, parts)
ICONS = {
    # --- signs of an action ---
    "add": ("Додати", ["M12 4V20", "M4 12H20"]),
    "remove": ("Прибрати", ["M4 12H20"]),
    "close": ("Закрити, очистити", ["M5 5L19 19", "M19 5L5 19"]),
    "check": ("Галочка логотипа: звірено, усе сходиться", [mark(2.7, 2, 20)]),
    "tick": ("Вибрано", ["M4 12.5L9.6 18.1L20 6.5"]),
    "checks": ("Перелік, який треба пройти", ["M3 6H15", "M3 12H11", "M3 18H8.5", "M11.5 16L15 19.5L21.3 12.3"]),
    "list_add": ("Додати до переліку", ["M3 6H21", "M3 12H12", "M3 18H9", "M17 12V21", "M12.5 16.5H21.5"]),
    "chevron_left": ("Назад на крок", ["M16 5L9 12L16 19"]),
    "chevron_right": ("Далі", ["M8 5L15 12L8 19"]),
    "chevron_up": ("Згорнути", ["M5 15L12 8L19 15"]),
    "chevron_down": ("Розгорнути", ["M5 9L12 16L19 9"]),
    "caret_down": ("Відкрити перелік", ["M7.5 9.8L12 14.3L16.5 9.8"]),
    "caret_up": ("Згорнути перелік", ["M7.5 14.3L12 9.8L16.5 14.3"]),
    "arrow_left": ("Назад", ["M21 12H4", "M11 5L4 12L11 19"]),
    "arrow_right": ("Перейти", ["M3 12H20", "M13 5L20 12L13 19"]),
    "arrow_up": ("Вище", ["M12 21V4", "M5 11L12 4L19 11"]),
    "arrow_down": ("Нижче", ["M12 3V20", "M5 13L12 20L19 13"]),
    "outgoing": ("Гроші йдуть від нас", ["M5 19L18.5 5.5", "M8 5H19V16"]),
    "incoming": ("Гроші йдуть до нас", ["M19 5L5.5 18.5", "M16 19H5V8"]),
    "open": ("Відкрити окремо", ["M11 5H4V20H19V13", "M11 13L19.6 4.4", "M14 4H20V10"]),
    "refresh": ("Оновити", ["M20 12A8 8 0 1 1 17.7 6.4", FORTH[1]]),
    "sync": ("Обмін триває", [*FORTH, *BACK]),
    "sync_problem": ("Обмін не вдався", [*FORTH, *BACK, "M12 8V12.7", sq(12, 15.7)]),
    "undo": ("Скасувати дію", ["M9.5 3.5L4 9L9.5 14.5", "M4 9H14A5.7 5.7 0 0 1 14 20.4H7"]),
    "reset": ("Повернути початкове", [*RESET]),
    "search": ("Пошук", [circle(10, 10, 7), "M15 15L21 21"]),
    "search_off": ("Нічого не знайдено", [circle(10, 10, 7), "M15 15L21 21", "M7 10H13"]),
    "filter": ("Відбір", ["M3 4H21L14 12.5V20.5L10 17.7V12.5Z"]),
    "filter_off": ("Зняти відбір", ["M12.5 4H3L10 12.5V17.7L14 20.5V12.5L15 11.3", *CROSS]),
    "sort": ("Порядок рядків", ["M3 6H21", "M3 12H15", "M3 18H9"]),
    "sliders": ("Налаштувати показ", ["M3 7H21", "M15 3V11", "M3 17H21", "M9 13V21"]),
    "settings": ("Налаштування", ["M12 2.6L20.2 7.3V16.7L12 21.4L3.8 16.7V7.3Z", circle(12, 12, 3)]),
    "more_vertical": ("Ще дії", [sq(12, 5, 3), sq(12, 12, 3), sq(12, 19, 3)]),
    "more": ("Ще", [sq(5, 12, 3), sq(12, 12, 3), sq(19, 12, 3)]),
    "menu": ("Розділи", ["M3 6H21", "M3 12H21", "M3 18H21"]),
    "expand_all": ("Розгорнути все", ["M6.5 9.5L12 4L17.5 9.5", "M6.5 14.5L12 20L17.5 14.5"]),
    "collapse_all": ("Згорнути все", ["M6.5 3.5L12 9L17.5 3.5", "M6.5 20.5L12 15L17.5 20.5"]),
    "copy": ("Копіювати", ["M9 9H20.5V21H9Z", "M15.5 4H4V16"]),
    "paste": ("Вставити", ["M8 5H4.5V21H19.5V5H16", "M8.5 3H15.5V7.5H8.5Z", light("M4.5 5H19.5V21H4.5Z")]),
    "paste_into": ("Скопіювати й вставити далі", ["M8 5H4.5V21H11", "M8.5 3H15.5V7.5H8.5Z", "M19.5 5V10", "M10 16H20.5", "M16 11L21 16L16 21"]),
    "edit": ("Змінити", ["M4 20V15.3L15.3 4L20 8.7L8.7 20Z", "M12 7.3L16.7 12"]),
    "write": ("Заповнити", ["M3 5H18", "M3 11H11", "M3 17H8", PEN_LOW]),
    "sign": ("Підписати", ["M8 15.5V11.5L16 3.5L20 7.5L12 15.5Z", "M3 20.5H21"]),
    "delete": ("Вилучити", ["M3 6H21", "M8.5 6V3H15.5V6", "M5.5 6V21H18.5V6", light("M5.5 6H18.5V21H5.5Z"), "M10 10V17", "M14 10V17"]),
    "restore": ("Повернути вилучене", ["M3 6H21", "M8.5 6V3H15.5V6", "M5.5 6V21H18.5V6", "M12 18V11", "M8.3 13.7L12 10L15.7 13.7", light("M5.5 6H18.5V21H5.5Z")]),
    "save": ("Записати", ["M4 4H16L20 8V20H4Z", "M8 4V9H14.5", "M8 20V14H16V20"]),
    "print": ("Друк", ["M7 8V3H17V8", "M7 17H3V8H21V17H17", "M7 13.5H17V21H7Z"]),
    "download": ("Завантажити", ["M12 3V15", "M6 9.5L12 15.5L18 9.5", "M4 20H20"]),
    "downloaded": ("Завантажено", ["M4 20H20", "M5.5 9.5L10.5 14.5L19 4.8"]),
    "upload": ("Вивантажити", ["M12 16V4.5", "M6 9.5L12 3.5L18 9.5", "M4 20H20"]),
    "share": ("Поділитися", ["M12 15V4", "M7.5 8L12 3.5L16.5 8", "M8 11H4V21H20V11H16"]),
    "link": ("Посилання", ["M10 7.5H3V16.5H10", "M14 7.5H21V16.5H14", "M7.5 12H16.5"]),
    "link_off": ("Без посилання", ["M9 7.5H3V16.5H9", "M15 7.5H21V16.5H15", "M12 5V8.5", "M12 15.5V19"]),
    "attach": ("Вкладення", ["M18.5 8V15.5A6.5 6.5 0 0 1 5.5 15.5V7A4.3 4.3 0 0 1 14.1 7V15.5A2.1 2.1 0 0 1 9.9 15.5V8.5"]),
    "send": ("Надіслати", ["M3.5 4L21 12L3.5 20L6.5 12Z", "M6.5 12H14"]),
    "log_out": ("Вийти", ["M12 4H4V20H12", "M9 12H20", "M15 6.5L20.5 12L15 17.5"]),
    "log_in": ("Увійти", ["M12 4H20V20H12", "M3 12H14", "M9 6.5L14.5 12L9 17.5"]),
    "play": ("Почати", ["M6.5 4.2L19 12L6.5 19.8Z"]),
    "run": ("Обробка", [RING, fill("M9.5 7.5L17 12L9.5 16.5Z")]),
    "pause": ("Призупинено", ["M8 4V20", "M16 4V20"]),
    "skip": ("Пропустити", ["M5 4.5L15 12L5 19.5Z", "M19 4V20"]),
    "based_on": ("Ввести на підставі", ["M3.5 4H13", "M8 4V16H20", "M15 11L20 16L15 21"]),
    "compare": ("Порівняти", ["M3 7.5H20", "M15.7 3L20.2 7.5L15.7 12", "M21 16.5H4", "M8.3 12L3.8 16.5L8.3 21"]),
    "difference": ("Різниця", [SHEET, "M12 8V14", "M9 11H15", "M9 17H15"]),
    "block": ("Заборонено", [RING, "M5.7 5.7L18.3 18.3"]),
    "pin": ("Закріпити", ["M8.5 3.5H15.5V10.5L18.5 15H5.5L8.5 10.5Z", "M12 15V22"]),
    "pinned": ("Закріплено", [fill("M7.4 2.4H16.6V10.2L20.5 16.1H3.5L7.4 10.2Z"), "M12 15V22"]),
    "star": ("Додати до обраних", [star(12, 12.7, 9.3, 4.2)]),
    "starred": ("В обраних", [fill(star(12, 12.7, 11.2, 5.1))]),
    "bookmark": ("Закладка", ["M6 3H18V20.5L12 16L6 20.5Z"]),
    "bookmark_add": ("Додати закладку", ["M5 3H19V21L12 16.8L5 21Z", "M12 6V13", "M8.5 9.5H15.5"]),
    "bookmarks": ("Закладки", ["M4.5 7.5H14.5V21L9.5 17.3L4.5 21Z", "M9 3H19.5V17.5"]),
    "show": ("Показати", ["M2.5 12C5 7.6 8 5.4 12 5.4C16 5.4 19 7.6 21.5 12C19 16.4 16 18.6 12 18.6C8 18.6 5 16.4 2.5 12Z", circle(12, 12, 2.7)]),
    "hide": ("Сховати", ["M2.5 12C5 7.6 8 5.4 12 5.4C16 5.4 19 7.6 21.5 12C19 16.4 16 18.6 12 18.6C8 18.6 5 16.4 2.5 12Z", "M4 3L20 21"]),

    # --- access ---
    "lock": ("Закрито", [LOCK, SHACKLE, "M12 14V17.8"]),
    "lock_open": ("Відкрито", [LOCK, "M8 10.5V6.5A4 4 0 0 1 15.8 5.3", "M12 14V17.8"]),
    "lock_time": ("Дата заборони змін", [LOCK, SHACKLE, "M11.4 13V17H15.5"]),
    "key": ("Ключ доступу", [circle(7.7, 16.3, 4.4), "M10.8 13.2L20.5 3.5", "M15.5 8.5L19.5 12.5"]),
    "key_off": ("Ключ відкликано", [circle(7.7, 16.3, 4.4), "M10.8 13.2L20.5 3.5", "M15.5 8.5L19.5 12.5", "M15.2 15.7L21 21.5", "M21 15.7L15.2 21.5"]),
    "password": ("Пароль", ["M2.5 6H21.5V18H2.5Z", sq(7.5, 12), sq(12, 12), sq(16.5, 12)]),
    "shield": ("Права доступу", [SHIELD, "M12 8V15.5"]),
    "shield_ok": ("Захищено", [SHIELD, "M7.8 11.5L11 14.7L16.2 8.7"]),

    # --- states ---
    "error": ("Помилка", [RING, "M12 6.8V13", sq(12, 16.2)]),
    "warning": ("Застереження", ["M12 3.4L21.8 20.4H2.2Z", "M12 9.3V14.2", sq(12, 17)]),
    "info": ("Довідка про поле", [RING, "M12 10.8V17", sq(12, 7.7)]),
    "help": ("Можливості програми", [RING, "M9 9.6A3 3 0 1 1 13.6 12.1C12.4 12.8 12 13.2 12 14.2", sq(12, 16.9)]),
    "question": ("Не визначено", ["M7.3 8.5A4.7 4.7 0 1 1 14.4 12.5C12.7 13.5 12 14.3 12 16.2", sq(12, 19.7)]),
    "idea": ("Підказка", ["M9 17.5H15", "M10 21H14", "M9 17.5V15.4C7.1 14 6 12 6 9.5A6 6 0 0 1 18 9.5C18 12 16.9 14 15 15.4V17.5", light("M9 17.5V15.4C7.1 14 6 12 6 9.5A6 6 0 0 1 18 9.5C18 12 16.9 14 15 15.4V17.5Z")]),
    "pending": ("Очікує", [RING, sq(8, 12, 2.4), sq(12, 12, 2.4), sq(16, 12, 2.4)]),
    "hourglass": ("Триває", ["M5 3.5H19", "M5 20.5H19", "M7 3.5V7L12 12L7 17V20.5", "M17 3.5V7L12 12L17 17V20.5", light("M7 20.5V17L12 12L17 17V20.5Z")]),
    "clock": ("Строк", [RING, "M12 6.5V12.6L16 15"]),
    "history": ("Журнал змін", [*RESET, "M12 7.8V12.6L15.3 14.6"]),
    "new_release": ("Новий випуск", [RING, "M12 17.3V8", "M7.8 11.7L12 7.5L16.2 11.7"]),
    "offline": ("Немає зв'язку", ["M7 18.5A4.6 4.6 0 0 1 6.5 9.4A6 6 0 0 1 17.9 10.2A4.2 4.2 0 0 1 17.5 18.5Z", "M4 2.5L20.5 21.5"]),
    "bug": ("Повідомити про проблему", ["M8 8.5V7A4 4 0 0 1 16 7V8.5", "M7 8.5H17V15.5A5 5 0 0 1 7 15.5Z", "M2.5 13H7", "M17 13H21.5", "M3.5 5.5L7.3 9.2", "M20.5 5.5L16.7 9.2", "M4 20.8L8 17.2", "M20 20.8L16 17.2"]),
    "magic": ("Заповнити самій програмі", ["M10.5 4L12.8 10.2L19 12.5L12.8 14.8L10.5 21L8.2 14.8L2 12.5L8.2 10.2Z", "M19 2.5V8.5", "M16 5.5H22"]),
    "robot": ("Помічник ШІ", ["M4 8H20V20H4Z", "M12 8V3", sq(9, 14, 2.8), sq(15, 14, 2.8)]),
    "bolt": ("Команда", ["M13.3 3L5.5 13.5H11.3L10.7 21L18.5 10.5H12.7Z"]),
    "flag": ("Віха", ["M5 22V4H19.5L15.8 8.5L19.5 13H5", light("M5 4H19.5L15.8 8.5L19.5 13H5Z")]),
    "scales": ("За законом, за політикою", ["M12 3V20", "M7 20.5H17", "M4 6H20", "M2.5 14L5.7 6.7L8.9 14Z", "M15.1 14L18.3 6.7L21.5 14Z"]),
    "stamp": ("Зареєстровано", ["M4 21H20", "M5 17V13H10V9.7L8.5 6.5V3H15.5V6.5L14 9.7V13H19V17Z"]),

    # --- papers ---
    "doc": ("Документ", [SHEET, "M9 12H15", "M9 16H15"]),
    "doc_blank": ("Файл", [SHEET]),
    "doc_posted": ("Проведений документ", [fill("M3.9 1.9H14.5L20.1 7.5V22.1H3.9Z"), cut("M8 11.5H16"), cut("M8 16H16")]),
    "doc_deleted": ("Позначено на вилучення", [SHEET, "M9 11L15 17", "M15 11L9 17"]),
    "doc_add": ("Новий документ", ["M11 3H5V21H19V13", "M9 16.5H15", *PLUS, PAGE]),
    "doc_search": ("Знайти в документі", ["M9.5 21H5V3H14L19 8V9.5", circle(14.8, 15, 3.7), "M17.4 17.6L21.6 21.8", PAGE]),
    "doc_open": ("Відкрити файл", ["M10.5 3H5V21H19V13.5", "M10.5 13.5L19.6 4.4", "M14 4H20V10", PAGE]),
    "doc_down": ("Записати як PDF", [SHEET, "M12 9.5V17", "M8.3 13.7L12 17.4L15.7 13.7"]),
    "doc_portrait": ("Книжкова сторінка", ["M6 3H18V21H6Z"]),
    "doc_landscape": ("Альбомна сторінка", ["M3 6H21V18H3Z"]),
    "receipt": ("Чек, накладна", [BILL, "M9 8H15", "M9 12.5H15"]),
    "percent_doc": ("ПДВ", [BILL, "M8.7 14.6L15.3 7.4", sq(9.2, 8.1), sq(14.8, 13.9)]),
    "journal": ("Журнал документів", [BOARD, sq(7.5, 9.2), "M11 9.2H18", sq(7.5, 14.8), "M11 14.8H18"]),
    "table": ("Таблиця", [BOARD, "M3 9.7H21", "M10 9.7V20"]),
    "rows": ("Рядки", [BOARD, "M3 9.4H21", "M3 14.7H21"]),
    "columns": ("Склад стовпців", [BOARD, "M9 4V20", "M15 4V20"]),
    "cards": ("Картки", ["M4 3.5H20V10H4Z", "M4 14H20V20.5H4Z"]),
    "tiles": ("Плитки", ["M4 4H10V10H4Z", "M4 14H10V20H4Z", "M14 14H20V20H14Z", "M14 4H20V10H14Z"]),
    "report": ("Звіт", [BOARD, "M8 16.5V12", "M12 16.5V7.5", "M16 16.5V10"]),
    "chart": ("Звітність", ["M3 13.5H7.6V21H3Z", "M9.7 8H14.3V21H9.7Z", "M16.4 3H21V21H16.4Z"]),
    "braces": ("Дані JSON", ["M9.5 3.5H7V10L4 12L7 14V20.5H9.5", "M14.5 3.5H17V10L20 12L17 14V20.5H14.5"]),
    "code": ("XML", ["M8.5 5.5L2.5 12L8.5 18.5", "M15.5 5.5L21.5 12L15.5 18.5"]),
    "plug": ("API", ["M8 2.5V8", "M16 2.5V8", "M5 8H19V11.5A7 7 0 0 1 5 11.5Z", "M12 18.5V22"]),
    "tree": ("Структура", ["M3 9H9V15H3Z", "M15 3H21V9H15Z", "M15 15H21V21H15Z", "M9 12H12", "M15 6H12V18H15"]),
    "contents": ("Зміст", ["M3 6H15", "M3 12H15", "M3 18H15", sq(20, 6), sq(20, 12), sq(20, 18)]),
    "book": ("Довідник", ["M12 6L9 4H3V19H9L12 21L15 19H21V4H15Z", "M12 6V21"]),
    "card_index": ("Довідники", ["M4 10.5H20V21H4Z", "M6 6.7H18", "M8 3H16", "M9 15H15"]),
    "folder": ("Тека", [FOLDER]),
    "folder_open": ("Відкрита тека", ["M3 20V4H10L12 7H19V11", "M3 20L6.5 11H22L18.5 20Z"]),
    "folder_add": ("Нова тека", [FOLDER, "M12 10V17", "M8.5 13.5H15.5"]),
    "archive": ("Архів", ["M3 4H21V9H3Z", "M5 9V20H19V9", light("M5 9H19V20H5Z"), "M9.5 13H14.5"]),
    "inbox": ("Вхідні", ["M6 4H18L21 13V20H3V13Z", "M3 13H8.5L10 16H14L15.5 13H21"]),
    "outbox": ("Ще не подано", ["M3 13V20H21V13H15.5L14 16H10L8.5 13Z", "M12 13V4", "M7.7 7.8L12 3.5L16.3 7.8"]),
    "image": ("Зображення", [BOARD, "M3 17.5L9 11.5L14 16.5L16.5 14L21 18.5", sq(15.5, 8.8)]),
    "note": ("Нотатка", ["M3 4H21V14L15 20H3Z", "M21 14H15V20"]),
    "chat": ("Питання", ["M3 4H21V16H12L7 20.5V16H3Z"]),
    "mail": ("Лист", ["M3 5H21V19H3Z", "M3.5 6L12 13L20.5 6"]),

    # --- days ---
    "calendar": ("Дата", [*MONTH]),
    "calendar_month": ("Робочий період", [*MONTH, sq(8.2, 13.8, 2.1), sq(12, 13.8, 2.1), sq(15.8, 13.8, 2.1), sq(8.2, 17.3, 2.1), sq(12, 17.3, 2.1)]),
    "calendar_range": ("Період", [*MONTH, "M8 15.5H16"]),
    "calendar_day": ("Сьогодні", [*MONTH, sq(9.5, 15.5, 4)]),
    "calendar_ok": ("Період закрито", [*MONTH, "M8.2 15.2L11 18L16 12.7"]),
    "calendar_off": ("Не цього періоду", [*MONTH, "M9.2 12.8L14.8 18.4", "M14.8 12.8L9.2 18.4"]),
    "calendar_edit": ("Змінити період", ["M9.5 21H4V5H20V9.5", "M8 2.5V7.5", "M16 2.5V7.5", "M4 10H14", PEN_LOW, light("M4 5H20V21H4Z")]),

    # --- places and things ---
    "home": ("Головне", ["M2.5 11.5L12 3.7L21.5 11.5", "M5.5 9.5V21H18.5V9.5", light("M5.5 9L12 3.7L18.5 9V21H5.5Z"), "M12 14.5V21"]),
    "tag": ("Продаж", ["M3.5 3.5H12L21 12.5L12.5 21L3.5 12Z", sq(8.2, 8.2)]),
    "basket": ("Закупівля", ["M2.5 9.5H21.5L19 20.5H5Z", "M7.5 9.5L11 3.5", "M16.5 9.5L13 3.5", "M9.7 13V17", "M14.3 13V17"]),
    "box": ("Склад", ["M12 2.9L20 7.4V16.6L12 21.1L4 16.6V7.4Z", "M4 7.4L12 11.9L20 7.4", "M12 11.9V21.1"]),
    "bank": ("Банк і каса", ["M12 3L21 8.7H3Z", "M6 11.5V17", "M12 11.5V17", "M18 11.5V17", "M3 20.5H21", light("M3 8.7H21V20.5H3Z")]),
    "wallet": ("Гроші", ["M17.5 7.5V3.7H3V20.5H21V7.5H3", light("M3 7.5H21V20.5H3Z"), sq(16.5, 14)]),
    "banknote": ("Зарплата", ["M5.5 4H18.5", "M2.5 7.5H21.5V19.5H2.5Z", circle(12, 13.5, 2.5)]),
    "coins": ("Кошти", [circle(9, 9, 5.9), "M17.2 9.6A6 6 0 1 1 9.6 17.2", light("M17.2 9.6A6 6 0 1 1 9.6 17.2A8 8 0 0 0 17.2 9.6Z")]),
    "exchange": ("Курси валют", ["M3 8.5H20.5L15 3", "M21 15.5H3.5L9 21"]),
    "euro": ("Валюта", [RING, "M15.8 8.7A4.4 4.4 0 1 0 15.8 15.3", "M7 12H13"]),
    "factory": ("Виробництво", ["M3 20.5V9.5L9 13.5V9.5L15 13.5V3.5H19L20.7 20.5Z"]),
    "company": ("Організація", [HOUSE, *WINDOWS]),
    "company_off": ("Організацію не вибрано", [HOUSE, *WINDOWS, *CROSS]),
    "company_add": ("Нова організація", [HOUSE, *WINDOWS, *PLUS]),
    "badge": ("Кадри", ["M3 6.5H21V21H3Z", "M12 2.5V6.5", sq(8.3, 12, 3.4), "M5.8 17H10.8", "M14 12H18", "M14 17H18"]),
    "person": ("Користувач", [circle(12, 7.7, 4.2), "M3.5 21.5C3.5 17 7 14.8 12 14.8C17 14.8 20.5 17 20.5 21.5", light("M3.5 21.5C3.5 17 7 14.8 12 14.8C17 14.8 20.5 17 20.5 21.5Z")]),
    "person_add": ("Новий користувач", [circle(9.3, 8.2, 4), "M2 21.5C2 17 5 15 9.3 15C13.6 15 16.6 17 16.6 21.5", "M18.8 3.5V10.5", "M15.3 7H22.3", light("M2 21.5C2 17 5 15 9.3 15C13.6 15 16.6 17 16.6 21.5Z")]),
    "person_ok": ("Підтверджено особою", [circle(9.3, 8.2, 4), "M2 21.5C2 17 5 15 9.3 15C13.6 15 16.6 17 16.6 21.5", "M15 7.5L17.8 10.3L22.5 4.8", light("M2 21.5C2 17 5 15 9.3 15C13.6 15 16.6 17 16.6 21.5Z")]),
    "people": ("Користувачі", [circle(8.6, 8, 3.8), "M2 21C2 16.8 4.6 15 8.6 15C12.6 15 15.2 16.8 15.2 21", light("M2 21C2 16.8 4.6 15 8.6 15C12.6 15 15.2 16.8 15.2 21Z"), "M15 4.3A3.8 3.8 0 0 1 15 11.7", "M17.5 15.2C20.3 15.9 22 17.7 22 21"]),
    "briefcase": ("Робоче місце", ["M3 8H21V20H3Z", "M8.5 8V4H15.5V8", "M3 13.5H21"]),
    "umbrella": ("Відпустка", ["M3 12.5A9 9 0 0 1 21 12.5Z", "M12 12.5V18.5A2.4 2.4 0 0 0 16.8 18.5", "M12 4V1.8"]),
    "fuel": ("Пальне", ["M4 21V3.5H14V21", "M2 21H16", "M4 10H14", "M14 13.5H17V17.5H21V8.5L17 4.5", light("M4 3.5H14V21H4Z")]),
    "till": ("Каса", ["M7 9V3.5H15V9", "M3 21V14.5L6 9H18L21 14.5V21Z", "M3 15.5H21"]),
    "map_pin": ("Місцеві податки", ["M12 21.4C12 21.4 5 15.4 5 9.8A7 7 0 0 1 19 9.8C19 15.4 12 21.4 12 21.4Z", sq(12, 9.8, 3.4)]),
    "school": ("Навчання", ["M12 4L2 9.3L12 14.6L22 9.3Z", "M6 11.5V17.5C9 20.3 15 20.3 18 17.5V11.5", light("M6 11.5H18V17.5C15 20.3 9 20.3 6 17.5Z")]),
    "calculator": ("Розрахувати", ["M5 3H19V21H5Z", "M9 7.7H15", sq(9.3, 12.5), sq(14.7, 12.5), sq(9.3, 16.8), sq(14.7, 16.8)]),
    "gauge": ("Ліміт", ["M4.3 18A9 9 0 1 1 19.7 18", "M12 14.5L16.5 8.3", sq(12, 14.5, 3), light("M4.3 18A9 9 0 1 1 19.7 18Z")]),
    "theme": ("Тема оформлення", [RING, fill("M12 3A9 9 0 0 1 12 21Z")]),
    "keyboard": ("Клавіші", ["M2 6H22V18H2Z", sq(6.4, 10.2, 2.1), sq(10.1, 10.2, 2.1), sq(13.9, 10.2, 2.1), sq(17.6, 10.2, 2.1), "M7.5 14.3H16.5"]),
    "database": ("База", ["M4 6C4 4.3 7.6 3 12 3C16.4 3 20 4.3 20 6C20 7.7 16.4 9 12 9C7.6 9 4 7.7 4 6V18C4 19.7 7.6 21 12 21C16.4 21 20 19.7 20 18V6",
                          light("M4 6C4 4.3 7.6 3 12 3C16.4 3 20 4.3 20 6V18C20 19.7 16.4 21 12 21C7.6 21 4 19.7 4 18Z"),
                          "M4 12C4 13.7 7.6 15 12 15C16.4 15 20 13.7 20 12"]),
    "server": ("Сервер", ["M3 3.5H21V10H3Z", "M3 14H21V20.5H3Z", sq(7.2, 6.8, 2.2), sq(7.2, 17.2, 2.2)]),
    "network": ("Мережа", ["M9 3H15V9H9Z", "M3 15H9V21H3Z", "M15 15H21V21H15Z", "M12 9V12", "M6 15V12H18V15"]),
    "module": ("Модуль", ["M8.5 8V5.7A2.7 2.7 0 0 1 13.9 5.7V8H17V11.2H18.4A2.7 2.7 0 0 1 18.4 16.6H17V21H4V8Z"]),

    # --- marks of a choice ---
    "box_off": ("Не позначено", ["M4 4H20V20H4Z"]),
    "box_on": ("Позначено", ["M4 4H20V20H4Z", "M7.6 12L10.8 15.2L16.6 8.6"]),
    "box_part": ("Позначено частково", ["M4 4H20V20H4Z", "M8 12H16"]),
    "circle": ("Кружок", [circle(12, 12, 8.4)]),
    "circle_on": ("Вибрано один", [circle(12, 12, 8.4), disc(12, 12, 4)]),
    "disc": ("Крапка", [disc(12, 12, 9)]),
    "square": ("Прямокутник", ["M3 5H21V19H3Z"]),
    "mic": ("Диктувати", ["M12 3A3.3 3.3 0 0 1 15.3 6.3V11A3.3 3.3 0 0 1 8.7 11V6.3A3.3 3.3 0 0 1 12 3Z", "M5 10.5V11A7 7 0 0 0 19 11V10.5", "M12 18V22"]),
    "side_menu": ("Згорнути чи розгорнути меню", ["M3 4.5H21V19.5H3Z", "M9 4.5V19.5"]),
}


def corner(a, c, b):
    """How far from the corner [c] between the lines from [a] and to [b] its curve starts."""
    v, w = (a[0] - c[0], a[1] - c[1]), (b[0] - c[0], b[1] - c[1])
    lv, lw = math.hypot(*v), math.hypot(*w)
    if not lv or not lw:
        return 0
    angle = math.acos(max(-1, min(1, (v[0] * w[0] + v[1] * w[1]) / lv / lw)))
    if angle > math.radians(170):
        return 0
    reach = CORNER / math.tan(angle / 2) if angle > math.radians(80) else CORNER * 0.8
    return min(reach, lv * 0.42, lw * 0.42)


def eased(data: str) -> pathops.Path:
    """The path data with the corners between its straight lines eased."""
    pen = RecordingPen()
    parse_path(data, pen)
    path = pathops.Path()
    out = TransformPen(path.getPen(), (FINE, 0, 0, FINE, 0, 0))
    start, here, steps = None, None, []

    def step(kind, points):
        nonlocal here
        if kind != "line" or math.dist(here, points[-1]) > 1e-6:
            steps.append((kind, here, points))
        here = points[-1]

    def finish(closed):
        nonlocal steps
        if not steps:
            return
        if closed and math.dist(here, start) > 1e-6:
            step("line", (start,))
        n = len(steps)
        # two equal lines, or two slanted ones, are the point of an arrow: it stays a point
        legs = [(abs(q[-1][0] - p[0]), abs(q[-1][1] - p[1])) for _, p, q in steps]
        arrow = not closed and (all(x > 1e-6 and y > 1e-6 for x, y in legs)
                                or n == 2 and abs(sum(legs[0]) - sum(legs[1])) < 0.2)
        cut_from, cut_to = [0] * n, [0] * n
        for i in range(n if closed else n - 1):
            this, after = steps[i], steps[(i + 1) % n]
            if this[0] == after[0] == "line" and not arrow:
                reach = corner(this[1], this[2][-1], after[2][-1])
                cut_to[i] = cut_from[(i + 1) % n] = reach
        toward = lambda p, q, by: tuple(p[k] + (q[k] - p[k]) * (by / (math.dist(p, q) or 1)) for k in (0, 1))
        kind, p, points = steps[0]
        out.moveTo(toward(p, points[-1], cut_from[0]) if kind == "line" else p)
        for i, (kind, p, points) in enumerate(steps):
            if kind != "line":
                (out.curveTo if kind == "curve" else out.qCurveTo)(*points)
                continue
            c = points[-1]
            end = toward(c, p, cut_to[i])
            out.lineTo(end)
            if cut_to[i]:
                after = steps[(i + 1) % n]
                go = toward(c, after[2][-1], cut_to[i])
                bend = lambda q: tuple(q[k] + (c[k] - q[k]) * 0.56 for k in (0, 1))
                out.curveTo(bend(end), bend(go), go)
        out.closePath() if closed else out.endPath()
        steps = []

    for op, points in pen.value:
        if op == "moveTo":
            start = here = points[0]
        elif op == "lineTo":
            step("line", points)
        elif op in ("curveTo", "qCurveTo"):
            step("curve" if op == "curveTo" else "quad", points)
        else:
            finish(op == "closePath")
    return path


def lined(data: str) -> pathops.Path:
    """The outline of a line along the path data."""
    path = eased(data)
    path.stroke(LINE * FINE, pathops.LineCap.BUTT_CAP, pathops.LineJoin.ROUND_JOIN, 4)
    path.convertConicsToQuads()
    path.simplify(fix_winding=True, keep_starting_points=False)
    return path


def drawn(parts) -> pathops.Path:
    """The outline of an icon: its lines and filled shapes as one shape."""
    whole = pathops.Path()
    for part in parts:
        if isinstance(part, light):
            continue
        if isinstance(part, cut):
            whole.simplify(fix_winding=True, keep_starting_points=False)
            whole = pathops.op(whole, lined(part), pathops.PathOp.DIFFERENCE)
            continue
        if isinstance(part, mark):
            data = MARK.read_text(encoding="utf8").split(' d="')[1].split('"')[0]
            k = part.size / 96 * FINE
            path = pathops.Path()
            parse_path(data, TransformPen(path.getPen(), (k, 0, 0, k, part.x * FINE, part.y * FINE)))
        elif isinstance(part, fill) and not isinstance(part, dot):
            path = eased(part)
        elif isinstance(part, dot):
            path = pathops.Path()
            parse_path(part, TransformPen(path.getPen(), (FINE, 0, 0, FINE, 0, 0)))
        else:
            path = lined(part)
        whole.addPath(path)
    whole.simplify(fix_winding=True, keep_starting_points=False)
    return whole


def lit(parts) -> pathops.Path:
    """The light of an icon: its bodies to the right of the slant through their middle."""
    body = pathops.Path()
    for part in parts:
        shape = isinstance(part, str) and not isinstance(part, (fill, cut)) and part.endswith("Z")
        if shape:
            path = eased(part)
            path.convertConicsToQuads()
            path.simplify(fix_winding=True, keep_starting_points=False)
            body = pathops.op(body, path, pathops.PathOp.UNION)
    if not list(body.segments):
        return body
    x0, y0, x1, y1 = body.bounds
    x, y, far = (x0 + x1) / 2, (y0 + y1) / 2, 2 * GRID * FINE
    side = pathops.Path()
    pen = side.getPen()
    pen.moveTo((x + SLANT * far, y - far))
    pen.lineTo((x + 3 * far, y - far))
    pen.lineTo((x + 3 * far, y + far))
    pen.lineTo((x - SLANT * far, y + far))
    pen.closePath()
    return pathops.op(body, side, pathops.PathOp.INTERSECTION)


def glyph(path: pathops.Path):
    pen = TTGlyphPen(None)
    k = EM / GRID / FINE
    path.draw(TransformPen(Cu2QuPen(pen, 0.5, reverse_direction=False), (k, 0, 0, -k, 0, EM)))
    return pen.glyph()


def camel(name: str) -> str:
    head, *rest = name.split("_")
    return head + "".join(r.capitalize() for r in rest)


def main() -> None:
    glyphs = {".notdef": TTGlyphPen(None).glyph()}
    glyphs |= {name: glyph(drawn(parts)) for name, (_, parts) in ICONS.items()}
    lights = {name: lit(parts) for name, (_, parts) in ICONS.items()}
    lights = {name: path for name, path in lights.items() if list(path.segments)}
    glyphs |= {f"{name}.light": glyph(path) for name, path in lights.items()}
    order = list(glyphs)
    font = FontBuilder(EM, isTTF=True)
    font.setupGlyphOrder(order)
    codes = {name: FIRST + i for i, name in enumerate(ICONS)}
    font.setupCharacterMap({code: name for name, code in codes.items()}
                           | {codes[name] + LIGHT: f"{name}.light" for name in lights})
    font.setupGlyf(glyphs)
    # The left bearing is the edge of the drawing, or a font engine would move it there.
    table = font.font["glyf"]
    font.setupHorizontalMetrics({name: (EM, getattr(table[name], "xMin", 0)) for name in order})
    font.setupHorizontalHeader(ascent=EM, descent=0)
    font.setupNameTable({"familyName": "VirnoIcons", "styleName": "Regular",
                         "copyright": "2026 The virno Authors, AGPL-3.0-only"})
    font.setupOS2(sTypoAscender=EM, sTypoDescender=0, usWinAscent=EM, usWinDescent=0)
    font.setupPost(keepGlyphNames=False)
    # The same drawing gives the same file: no time of the build in it.
    font.setupHead(unitsPerEm=EM, created=0, modified=0)
    font.font.recalcTimestamp = False
    font.save(FONT)

    lines = [
        "// Made by tool/ui_icons.py: change the drawings there.",
        "import 'package:flutter/widgets.dart';",
        "",
        "/// The icons of virno, drawn for it by the rules of its brand book (`docs/brand/`): one",
        "/// line of 2 on a grid of 24 with flat ends and eased corners. An icon with a body has a",
        "/// second layer, the light that falls on it at the angle of the check mark ([lightOf]); a",
        "/// place of the program shows both (`DuoIcon`), a button the line alone.",
        "///",
        "/// [check] is the check mark of the logo and says one thing: checked, it agrees. It is",
        "/// never put in a frame and never marks a choice; a choice has the plain [tick].",
        "///",
        "/// The only icons of the interface: `icons_style_test.dart` lets no icon of Material into",
        "/// the code of the client.",
        "abstract final class DsIcons {",
        "  static const String _font = 'VirnoIcons';",
    ]
    for i, (name, (text, _)) in enumerate(ICONS.items()):
        lines += ["", f"  /// {text}.", f"  static const {camel(name)} = IconData(",
                  f"    0x{FIRST + i:x},", "    fontFamily: _font,", "  );"]
    lines += ["", "  /// Every icon by its name.", "  static const all = <String, IconData>{"]
    lines += [f"    '{camel(n)}': {camel(n)}," for n in ICONS]
    lines += ["  };", "", "  /// The light of [icon], the layer under its line; `null` for an icon without a body.",
              "  static IconData? lightOf(IconData icon) =>",
              "      icon.fontFamily == _font ? _lights[icon.codePoint] : null;",
              "", "  static const _lights = <int, IconData>{"]
    lines += [f"    0x{codes[n]:x}: IconData(0x{codes[n] + LIGHT:x}, fontFamily: _font)," for n in lights]
    lines += ["  };", "}", ""]
    NAMES.parent.mkdir(parents=True, exist_ok=True)
    NAMES.write_text("\n".join(lines), encoding="utf8")
    print(f"{len(ICONS)} icons, {len(lights)} with a light, {FONT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
