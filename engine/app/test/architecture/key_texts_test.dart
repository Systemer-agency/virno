// On-screen text that says which key does something («Записів немає. Натисніть
// Ins, щоб створити.», «Enter або подвійне клацання — відкрити документ»,
// «Спершу запишіть договір (Ctrl+S)», «Alt+1…5 — Рядки, Колонки…») tells a
// touch user nothing they can do: a phone or a tablet has no Ins, no Ctrl+S, no
// F2 and no double click. Such text is chosen by input mode in one place:
// `AppCommands.byInput` (one text for the keys and one for a finger) or
// `AppCommands.withKey` («Створіть договір (Ins)» → «Створіть договір» under a
// finger).
//
// So every string literal of `lib/` that names a key (Ins, Del, Esc, Enter,
// Tab, PgUp, PgDn, Home, End, F1–F12, Ctrl+…, Alt+…, Shift+…: the names
// `AppCommands.hint` gives) or a double click must be inside the arguments of
// one of these two. There are no exceptions (no ratchets): a mouse tooltip is
// chosen too, and a key hint comes from `AppCommands.hint`. A literal that is
// nothing but the name of a key («Ins», «Ctrl+») tells the user to do nothing:
// it is an entry in the table of names that `AppCommands.hint` reads.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Matches a literal that names a key (as `AppCommands.hint` writes it: «Ins»,
/// «F2», «Ctrl+S», «Alt+PgUp») or a mouse double click. In the texts of `lib/`,
/// «Пробіл» and the arrows appear only next to such a name.
final _keyText = RegExp(
  r'(?<![\wА-Яа-яІіЇїЄєҐґ])(?:Ins|Del|Esc|Enter|Tab|PgUp|PgDn|Home|End|F(?:1[0-2]|[1-9]))(?![\w])'
  r'|(?<![\w])(?:Ctrl|Alt|Shift)\+'
  r'|[Пп]одвійн\S* клац',
);

/// The calls that choose a text by the mode of input.
const _choosers = ['AppCommands.byInput', 'AppCommands.withKey'];

/// A literal that is only the name of a key: the table of `AppCommands.hint`.
final _bareName = RegExp(
  r'^(?:Ins|Del|Esc|Enter|Tab|PgUp|PgDn|Home|End|F(?:1[0-2]|[1-9])|'
  r'(?:Ctrl|Alt|Shift)\+)$',
);

/// The literals of [src] that name a key or a double click outside the
/// arguments of [_choosers]: their line numbers.
List<int> unchosenKeyTexts(String src) {
  // Strings are kept: a chooser is often inside an interpolation of a longer
  // text («Договорів немає. ${AppCommands.withKey(…)}.»).
  final code = blankComments(src);
  final ranges = [
    for (final name in _choosers)
      for (final (_, open) in callsOf(code, name))
        (open, closingOf(code, open)),
  ];
  // Checks the position of the words, not where their literal starts, so a text
  // chosen inside an interpolation of a longer literal counts as chosen too.
  return [
    for (final l in stringLiterals(src))
      if (!_bareName.hasMatch(l.value))
        for (final m in _keyText.allMatches(l.value))
          if (!ranges.any(
            (r) => l.start + m.start > r.$1 && l.start + m.start < r.$2,
          ))
            lineOf(src, l.start + m.start),
  ];
}

void main() {
  test('every text of lib/ that names a key or a double click is chosen by '
      'the mode of input', () {
    final found = [
      for (final (path, src) in libSources())
        if (unchosenKeyTexts(src) case final lines when lines.isNotEmpty)
          '${path.substring('lib/'.length)}: ${lines.join(', ')}',
    ];
    expect(
      found,
      isEmpty,
      reason:
          'Текст з назвою клавіші (Ins, Del, F2, Ctrl+S, Alt+1…) чи '
          'подвійним клацанням не знає про дотик: оберіть його через '
          'AppCommands.byInput (текст для клавіш і для пальця) чи '
          'AppCommands.withKey («… (Ctrl+S)»):\n${found.join('\n')}',
    );
  });

  // A Mac keyboard has no Ins, so a text names the key by
  // `AppCommands.createKey`: «Ins», on a Mac «⌥=».
  test('no text of lib/ writes «Ins» itself', () {
    final ins = RegExp(r'(?<![\wА-Яа-яІіЇїЄєҐґ])Ins(?!\w)');
    final found = [
      for (final (path, src) in libSources())
        for (final l in stringLiterals(src))
          if (!_bareName.hasMatch(l.value) && ins.hasMatch(l.value))
            '${path.substring('lib/'.length)}:${lineOf(src, l.start)}',
    ];
    expect(found, isEmpty, reason: 'write \${AppCommands.createKey}');
  });

  test('the scanner: a text with a key outside byInput / withKey counts; '
      'inside them, in comments and in other words it does not', () {
    expect(unchosenKeyTexts("Text('Записів немає. Натисніть Ins.')"), [1]);
    // Enter and the double click: two names on the line
    expect(unchosenKeyTexts("Text('Enter або подвійне клацання — відкрити')"), [
      1,
      1,
    ]);
    expect(
      unchosenKeyTexts(
        "AppCommands.byInput(context, keys: 'Ins — додати', touch: '')",
      ),
      isEmpty,
    );
    expect(
      unchosenKeyTexts(
        "Text('Рядки · \${AppCommands.byInput(context, keys: 'Ins — додати', "
        "touch: '')}')",
      ),
      isEmpty,
    );
    expect(
      unchosenKeyTexts(
        "AppCommands.withKey(context, 'Створіть договір', AppCommands.create)",
      ),
      isEmpty,
    );
    expect(unchosenKeyTexts("// Ins — додати\nText('Додати')"), isEmpty);
    // The table of key names: a literal that is only a name.
    expect(unchosenKeyTexts("{insert: 'Ins', control: 'Ctrl+'}"), isEmpty);
    expect(unchosenKeyTexts("Text('Ins')"), isEmpty);
    expect(unchosenKeyTexts("Text('Ins — додати')"), [1]);
    expect(unchosenKeyTexts("Text('Instance, Insert')"), isEmpty);
    expect(unchosenKeyTexts("Text('Подвійне клацання — розгорнути')"), [1]);
    // Every key name is reported.
    for (final text in [
      'Спершу запишіть договір (Ctrl+S)',
      'Зняти ручний запис — Del у таблиці',
      'Enter / F2 — змінити',
      'Alt+1…5 — Рядки, Колонки',
      'Попередній збіг (Shift+Enter)',
      'Esc — закрити',
      'F12 — дерево',
      'Усі вкладки (Alt+PgUp / Alt+PgDn)',
    ]) {
      // A line with two names of keys counts each of them.
      expect(unchosenKeyTexts("Text('$text')").toSet(), {1}, reason: text);
    }
    expect(
      unchosenKeyTexts(
        "AppCommands.withKey(context, 'Готово', AppCommands.submit)",
      ),
      isEmpty,
    );
    expect(
      unchosenKeyTexts(
        "AppCommands.byInput(context, keys: 'Alt+1…5 — Рядки', touch: '')",
      ),
      isEmpty,
    );
    // Words that only look like the names of keys.
    for (final text in [
      'Delta, Tabula, Endless, Homeland',
      'Форма Ф1, F10a, AF1',
      'Форма 1ДФ, ФОП 3 групи',
      'Офіс F',
      'ALTA+ і CTRLX',
      // Not matched inside identifiers, tab names or the codes of ДПС forms.
      'reEntered, periodEnd, EndDate, TabBar, HomePage, Escrow',
      'J0200126, F0103306, F1201014, F30',
    ]) {
      expect(unchosenKeyTexts("Text('$text')"), isEmpty, reason: text);
    }
  });
}
