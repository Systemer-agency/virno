// Architecture guard of the design system: buttons, colours, font sizes and
// tooltips get their look from lib/core/ui/ds/ and the theme. A feature fails
// here if it styles a button by hand, sizes a button icon, leaves an icon
// button without a tooltip, paints a destructive action in the normal colours,
// or writes a raw colour or its own font size. The failure gives the file, the
// line and the component or token to use instead.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Homes of the look: the design system and the theme built from it.
const _homes = ['lib/core/ui/ds/', 'lib/core/theme/'];

/// Material buttons and chips. The look of all of them is the theme's.
const _buttons = [
  'FilledButton',
  'FilledButton.icon',
  'FilledButton.tonal',
  'FilledButton.tonalIcon',
  'OutlinedButton',
  'OutlinedButton.icon',
  'TextButton',
  'TextButton.icon',
  'ElevatedButton',
  'ElevatedButton.icon',
  ..._iconButtons,
  'MenuItemButton',
  'SubmenuButton',
  'SegmentedButton',
  'ButtonSegment',
  'ChoiceChip',
  'FilterChip',
  'ActionChip',
  'InputChip',
  'Chip',
];

const _iconButtons = [
  'IconButton',
  'IconButton.filled',
  'IconButton.filledTonal',
  'IconButton.outlined',
];

/// Buttons with a text label, where a destructive verb must be a
/// `DangerButton`.
const _labelled = [
  'FilledButton',
  'FilledButton.icon',
  'FilledButton.tonal',
  'FilledButton.tonalIcon',
  'OutlinedButton',
  'OutlinedButton.icon',
  'TextButton',
  'TextButton.icon',
  'ElevatedButton',
  'ElevatedButton.icon',
];

/// Arguments of a button that hold its icon.
const _iconArgs = {
  'icon',
  'selectedIcon',
  'leadingIcon',
  'trailingIcon',
  'avatar',
};

/// Geometry of an icon button: the theme's, or `ToolbarIconButton(dense:)`.
const _iconButtonGeometry = {
  'iconSize',
  'visualDensity',
  'padding',
  'constraints',
  'splashRadius',
  'style',
};

/// Labels that start with these verbs destroy or unprotect data, so their
/// buttons are `DangerButton`s («Небезпечні дії»). A bare «Позначити» confirms
/// many things («Позначити поданою»), so only the deletion mark is recognised;
/// that its short confirmation in a dialog is a `DangerButton` is left to code
/// review.
final _destructive = RegExp(
  "['\"](Видалити|Вилучити|Скинути|Очистити|Розпровести|"
  'Позначити на вилучення|Зняти заборону|Відкрити місяць)',
);

/// Dismissive actions: always a `TextButton` (never the primary filled one).
final _dismissive = RegExp(
  r"^(const\s+)?Text\(\s*'(Закрити|Скасувати)( \(Esc\))?'",
);

/// Filled and outlined buttons, where a dismissive label does not belong.
const _emphasized = [
  'FilledButton',
  'FilledButton.icon',
  'FilledButton.tonal',
  'FilledButton.tonalIcon',
  'OutlinedButton',
  'OutlinedButton.icon',
  'ElevatedButton',
  'ElevatedButton.icon',
];

/// Arguments of `Tooltip(...)` that only the theme sets.
const _tooltipLook = {
  'waitDuration',
  'showDuration',
  'exitDuration',
  'textStyle',
  'decoration',
  'padding',
  'margin',
  'height',
  'constraints',
  'verticalOffset',
  'preferBelow',
};

/// Raw colours; `Colors.transparent` is the absence of a colour.
final _rawColor = RegExp(
  r'(?<![\w.])(Color\s*\(\s*0x|Color\.from(ARGB|RGBO)\s*\(|'
  r'Colors\.(?!transparent\b)\w+)',
);

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  if (_homes.any(path.startsWith)) return const [];
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, lineOf(src, offset), message));

  // Button styles are built only in the design system.
  for (final m in RegExp(r'\b(\w+)\.styleFrom\s*\(').allMatches(src)) {
    report(
      m.start,
      '${m[1]}.styleFrom outside the design system: the theme styles '
      'buttons; a destructive action is DangerButton',
    );
  }
  for (final (at, _) in callsOf(src, 'ButtonStyle')) {
    report(at, 'ButtonStyle by hand: use the theme or a component of ds/');
  }

  for (final call in _buttons) {
    for (final (at, open) in callsOf(src, call)) {
      final args = namedArgsAt(src, open);
      final style = args['style'];
      if (style != null && !fromDs(style.value)) {
        report(at, '$call(style: …): buttons get their look from the theme');
      }
      for (final name in _iconArgs.intersection(args.keys.toSet())) {
        final a = args[name]!;
        final value = src.substring(a.start, a.end);
        for (final (iconAt, iconOpen) in callsOf(value, 'Icon')) {
          final size = namedArgsAt(value, iconOpen)['size'];
          if (size != null && !fromDs(size.value)) {
            report(
              a.start + iconAt,
              'icon size in $call($name: …): the theme sizes button '
              'icons (DsSize.iconMd)',
            );
          }
        }
      }
      if (_iconButtons.contains(call)) {
        if (!args.containsKey('tooltip')) {
          report(at, '$call without a tooltip: use ToolbarIconButton');
        }
        for (final name in _iconButtonGeometry.intersection(
          args.keys.toSet(),
        )) {
          if (name == 'style') continue; // reported above
          if (!fromDs(args[name]!.value)) {
            report(
              at,
              '$call($name: …): icon buttons are sized by the theme; '
              'use ToolbarIconButton(dense: true) in a grid row',
            );
          }
        }
      }
      if (_emphasized.contains(call)) {
        for (final name in ['child', 'label']) {
          final a = args[name];
          if (a == null) continue;
          final m = _dismissive.firstMatch(source.substring(a.start, a.end));
          if (m != null) {
            report(
              at,
              '«${m[2]}» on $call: a dismissive action is a TextButton',
            );
          }
        }
      }
      if (_labelled.contains(call)) {
        for (final name in ['child', 'label']) {
          final a = args[name];
          if (a == null) continue;
          final m = _destructive.firstMatch(source.substring(a.start, a.end));
          if (m != null) {
            report(
              at,
              'destructive action «${m[1]}…» on $call: use DangerButton',
            );
          }
        }
      }
    }
  }

  for (final (at, open) in callsOf(src, 'Tab')) {
    final height = namedArgsAt(src, open)['height'];
    if (height != null && !fromDs(height.value)) {
      report(at, 'Tab(height: …): every tab is DsSize.tab high');
    }
  }

  for (final m in _rawColor.allMatches(src)) {
    report(
      m.start,
      'raw colour ${m[1]}: use the colorScheme, StatusTone '
      '(scheme.toneColor) or a DsPalette/DsPaper token',
    );
  }

  for (final m in RegExp(r'\bfontSize\s*:').allMatches(src)) {
    final value = valueAfter(src, m.end - 1);
    if (!fromDs(value)) {
      report(
        m.start,
        'fontSize: $value outside the scale: use a text role (DsText…) '
        'or DsFontSize',
      );
    }
  }
  for (final m in RegExp(r'\bfontFamily\s*:').allMatches(src)) {
    final value = valueAfter(src, m.end - 1);
    if (!fromDs(value)) {
      report(m.start, 'fontFamily by hand: use DsText.mono / DsFont');
    }
  }
  for (final (at, open) in callsOf(src, 'Tooltip')) {
    final args = namedArgsAt(src, open);
    for (final name in _tooltipLook.intersection(args.keys.toSet())) {
      if (!fromDs(args[name]!.value)) {
        report(at, 'Tooltip($name: …): tooltips look as the theme says');
      }
    }
  }

  return found;
}

void main() {
  group('scanner', () {
    // The scanner itself: what it must and must not report.
    List<String> messages(String code, [String path = 'lib/features/x.dart']) =>
        [for (final v in scan(path, code)) v.message];

    test('reports hand-made button styles', () {
      expect(
        messages('''
          FilledButton(
            style: FilledButton.styleFrom(backgroundColor: c),
            onPressed: f, child: const Text('OK'));'''),
        [contains('styleFrom'), contains('FilledButton(style')],
      );
      expect(messages('final s = ButtonStyle(padding: p);'), [
        contains('ButtonStyle by hand'),
      ]);
      expect(
        messages(
          'OutlinedButton.icon(style: myStyle, onPressed: f, '
          "icon: const Icon(DsIcons.add), label: const Text('Додати'));",
        ),
        [contains('OutlinedButton.icon(style')],
      );
    });

    test('reports sized button icons, not other icons', () {
      expect(
        messages('''
          FilledButton.icon(onPressed: f,
            icon: const Icon(DsIcons.add, size: 18),
            label: const Text('Додати'));
          MenuItemButton(
            leadingIcon: Icon(DsIcons.info, size: 18, color: c),
            child: t);
          ButtonSegment(value: 1, icon: Icon(DsIcons.journal, size: 16));
          Row(children: [Icon(DsIcons.warning, size: 18)]);
          TextButton.icon(onPressed: f,
            icon: const Icon(DsIcons.add, size: DsSize.iconSm), label: l);'''),
        [
          contains('FilledButton.icon(icon'),
          contains('MenuItemButton(leadingIcon'),
          contains('ButtonSegment(icon'),
        ],
      );
    });

    test('reports icon buttons without a tooltip or with own geometry', () {
      expect(messages('IconButton(onPressed: f, icon: const Icon(Icons.x));'), [
        contains('without a tooltip'),
      ]);
      expect(
        messages(
          '''
          IconButton(tooltip: 't', onPressed: f, iconSize: 16,
            visualDensity: VisualDensity.compact, icon: const Icon(Icons.x));''',
        ),
        [contains('iconSize'), contains('visualDensity')],
      );
      expect(
        messages(
          "IconButton(tooltip: 'Закрити', onPressed: f, "
          'icon: const Icon(DsIcons.close));',
        ),
        isEmpty,
      );
    });

    test('reports destructive labels on plain buttons', () {
      expect(
        messages('''
          FilledButton(onPressed: f, child: const Text('Видалити'));
          OutlinedButton.icon(onPressed: f, icon: const Icon(DsIcons.delete),
            label: const Text('Скинути базу…'));
          TextButton(onPressed: f,
            child: Text(mark ? 'Позначити на вилучення' : 'Зняти'));
          FilledButton(onPressed: f, child: const Text('Позначити поданою'));
          FilledButton(onPressed: f, child: const Text('Зберегти'));
          DangerButton(onPressed: f, label: const Text('Видалити'));
          TextButton(onPressed: f, child: const Text('Зняти позначку'));'''),
        [
          contains('«Видалити…» on FilledButton'),
          contains('«Скинути…» on OutlinedButton.icon'),
          contains('«Позначити на вилучення…» on TextButton'),
        ],
      );
    });

    test('reports dismissive actions on emphasized buttons', () {
      expect(
        messages('''
          FilledButton(onPressed: f, child: const Text('Закрити'));
          OutlinedButton(onPressed: f, child: Text('Скасувати'));
          TextButton(onPressed: f, child: const Text('Закрити'));
          FilledButton(onPressed: f, child: const Text('Закрити місяць'));'''),
        [
          contains('«Закрити» on FilledButton'),
          contains('«Скасувати» on OutlinedButton'),
        ],
      );
    });

    test('reports raw colours, font sizes, families and tooltip looks', () {
      expect(
        messages('''
          final a = Colors.green.shade700;
          final b = const Color(0xFF2E7D32);
          final t = Colors.transparent;
          Text('a', style: TextStyle(fontSize: 12, fontFamily: 'monospace'));
          Text('b', style: t.copyWith(fontSize: DsFontSize.caption));
          Tooltip(message: m, waitDuration: const Duration(seconds: 1),
            child: c);
          Tooltip(message: m, child: c);
          Tab(height: 40, text: 'a');
          Tab(height: DsSize.tab, text: 'b');
          TabBar(tabs: const []);'''),
        [
          contains('Tab(height'),
          contains('Colors.green'),
          contains('Color(0x'),
          contains('fontSize: 12'),
          contains('fontFamily'),
          contains('Tooltip(waitDuration'),
        ],
      );
    });

    test('ignores comments, strings, the design system and lookalikes', () {
      const code = '''
        // FilledButton.styleFrom(backgroundColor: Colors.red)
        final s = 'IconButton(onPressed: f) fontSize: 12 Colors.red';
        final b = MyIconButton(onPressed: f);
        final c = scheme.toneColor(StatusTone.success);
        FilledButton(onPressed: f, child: Text('Розрахувати \${x.y}'));
        ''';
      expect(messages(code), isEmpty);
      expect(
        messages(
          'final s = FilledButton.styleFrom(); '
              'Text(a, style: TextStyle(fontSize: 12));',
          'lib/core/ui/ds/buttons/button_style.dart',
        ),
        isEmpty,
      );
    });
  });

  test('buttons, colours, font sizes and tooltips come from the design '
      'system', () {
    final violations = [
      for (final (path, source) in libSources()) ...scan(path, source),
    ];
    if (violations.isNotEmpty) {
      fail(
        'The look comes from lib/core/ui/ds/ and the theme:\n'
        '${violations.join('\n')}',
      );
    }
  });
}
