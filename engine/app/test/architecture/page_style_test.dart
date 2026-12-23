// Architecture guard for the design system («Сторінки й вкладки»): page chrome
// (tabs, switchers, busy bars, titled cards, section titles and icon commands)
// comes from lib/core/ui/ds/ (ds/page/, ds/tabs/, ds/buttons/). A feature that
// builds a raw TabBar, a SegmentedButton, a ChoiceChip strip, a busy
// LinearProgressIndicator, a Card with a hand-made title or a raw IconButton
// fails here, with the file, the line and the component to use.
//
// Like the other guards, the scanner reads the source with comments and string
// contents blanked out.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The design-system home: the only place that builds page chrome.
const _dsDir = 'lib/core/ui/ds/';

/// Constructors replaced by the design system, with the replacement.
const _forbiddenCalls = {
  'TabBar': 'AppTabBar (or SectionTabs)',
  'TabBarView': 'AppTabView (or SectionTabs)',
  // One motion of the tabs:
  // the controller of the design system moves them for DsDuration.tab.
  'DefaultTabController': 'AppTabController (or SectionTabs)',
  'TabController': 'AppTabController, or AppTabBar(selected:, onSelected:)',
  'Tab': 'AppTab in AppTabBar / SectionTabs',
  'SegmentedButton': 'AppSegmented',
  'ButtonSegment': 'AppSegment in AppSegmented',
  'ChoiceChip':
      'AppTabBar (switching what the page shows) or AppSegmented (a mode)',
};

/// Files that may keep a raw `IconButton`, and why. Empty:
/// the dialog headers and the month picker's year arrows are
/// `ToolbarIconButton`s of `AppDialog` / `MonthPickerDialog`.
const iconButtonAllowList = <String>{};

/// Files that may use the Material title styles directly: the built-in help
/// maps the heading levels of an article (h2…h6) onto the type scale.
const titleStyleAllowList = {'lib/features/help/help_page/help_page.dart'};

/// The section-title styles of the Material scale: a screen uses
/// `SectionTitle` (or `DsText.title` / `SectionTitle.styleOf`) instead.
final _titleStyle = RegExp(r'\.textTheme\.(titleSmall|titleMedium)\b');

/// A title written by hand inside a card. (`DsText.title` alone is also the
/// style of a large figure, such as a total tile, and is not a title.)
final _cardTitle = RegExp(
  r'\.textTheme\.title(Small|Medium|Large)\b|'
  r'(?<![\w.])SectionTitle(\.minor)?\(',
);

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  if (path.startsWith(_dsDir)) return const [];
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, lineOf(src, offset), message));

  for (final MapEntry(key: call, value: instead) in _forbiddenCalls.entries) {
    for (final (at, _) in callsOf(src, call)) {
      report(at, '$call outside the design system: use $instead');
    }
  }
  for (final (at, open) in callsOf(src, 'LinearProgressIndicator')) {
    if (!namedArgsAt(src, open).containsKey('value')) {
      report(
        at,
        'busy LinearProgressIndicator: use BusyBar (it keeps its height); '
        'a meter with `value:` is allowed',
      );
    }
  }
  for (final (at, open) in callsOf(src, 'Card')) {
    final args = src.substring(open, closingOf(src, open));
    if (_cardTitle.hasMatch(args)) {
      report(at, 'Card with a title of its own: use TitledCard');
    }
  }
  // Chips are a choice of several values; a yes/no is a check box.
  for (final (at, open) in callsOf(src, 'FilterChip')) {
    final selected = namedArgsAt(src, open)['selected']?.value ?? '';
    if (!selected.contains('.contains(')) {
      report(
        at,
        'a lone FilterChip looks like a button: use '
        'DsCheckboxField.inline; chips are for a choice of several values '
        '(`selected: values.contains(v)`)',
      );
    }
  }
  if (!titleStyleAllowList.contains(path)) {
    for (final m in _titleStyle.allMatches(src)) {
      report(
        m.start,
        '${m[1]} as a heading: use SectionTitle (SectionTitle.minor for a '
        'group label), or DsText.title / SectionTitle.styleOf',
      );
    }
  }
  if (!iconButtonAllowList.contains(path)) {
    for (final (at, _) in callsOf(src, 'IconButton')) {
      report(at, 'raw IconButton: use ToolbarIconButton');
    }
  }
  return found;
}

void main() {
  group('scanner', () {
    List<String> messages(String code, {String path = 'lib/features/x.dart'}) =>
        [for (final v in scan(path, code)) v.message];

    test('reports raw tabs, switchers, busy bars, cards and titles', () {
      expect(
        messages('''
          TabBar(tabs: [Tab(text: 'a')]);
          TabBarView(children: c);'''),
        [contains('AppTabBar'), contains('AppTabView'), contains('AppTab in')],
      );
      expect(
        messages('''
          DefaultTabController(length: 2, child: c);
          TabController(length: 2, vsync: this);'''),
        [contains('AppTabController (or'), contains('AppTabController, or')],
      );
      expect(
        messages(
          'SegmentedButton<int>(segments: [ButtonSegment(value: 1)], '
          'selected: {1});',
        ),
        [contains('AppSegmented'), contains('AppSegment')],
      );
      expect(messages('ChoiceChip(label: l, selected: true);'), [
        contains('AppTabBar'),
      ]);
      expect(messages('const LinearProgressIndicator(minHeight: 2);'), [
        contains('BusyBar'),
      ]);
      expect(
        messages('''
          Card(child: Column(children: [
            Text(t, style: theme.textTheme.titleMedium),
          ]));'''),
        [contains('TitledCard'), contains('SectionTitle')],
      );
      expect(messages('Card(child: SectionTitle(t));'), [
        contains('TitledCard'),
      ]);
      expect(messages('Text(t, style: Theme.of(c).textTheme.titleSmall);'), [
        contains('SectionTitle'),
      ]);
      expect(
        messages(
          'IconButton(tooltip: "a", onPressed: f, icon: const Icon(i));',
        ),
        [contains('ToolbarIconButton')],
      );
      expect(
        messages('FilterChip(label: l, selected: _post, onSelected: f);'),
        [contains('DsCheckboxField.inline')],
      );
    });

    test('ignores the design system, meters, lookalikes and strings', () {
      expect(
        messages('''
          // TabBar(tabs: []) in a comment
          final s = 'ChoiceChip(';
          AppTabBar(tabs: [AppTab('a')]);
          AppTabController(length: 2, child: c);
          FilterChip(label: l, selected: on.contains(v), onSelected: f);
          LinearProgressIndicator(value: 0.4, minHeight: 6);
          Card(clipBehavior: Clip.antiAlias, child: DenseTable(rows: r));
          TitledCard(title: 'a', child: c);
          ToolbarIconButton(tooltip: 'a', icon: i, onPressed: f);
          Text(t, style: DsText.title(context));
          Text(t, style: theme.textTheme.titleLarge);'''),
        isEmpty,
      );
      expect(
        messages(
          'TabBar(tabs: [Tab(text: "a")]); IconButton(onPressed: f);',
          path: 'lib/core/ui/ds/tabs/app_tab_bar/app_tab_bar.dart',
        ),
        isEmpty,
      );
      expect(
        messages(
          'h3: t.textTheme.titleMedium;',
          path: titleStyleAllowList.first,
        ),
        isEmpty,
      );
    });
  });

  test('page chrome comes from lib/core/ui/ds/', () {
    final violations = [
      for (final (path, source) in libSources()) ...scan(path, source),
    ];
    if (violations.isNotEmpty) {
      fail(
        'Tabs, switchers, busy bars, titled cards, section titles and icon '
        'commands come from lib/core/ui/ds/:\n${violations.join('\n')}',
      );
    }
  });
}
