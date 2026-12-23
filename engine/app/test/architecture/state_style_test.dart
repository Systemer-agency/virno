// Architecture guard for the design system («Стани, банери, статуси»): banners,
// statuses, loading states and snack bars come from lib/core/ui/ds/ and the
// shared state widgets. A feature that builds a banner from a tinted container,
// maps a status to colors itself, or shows a raw SnackBar or a raw spinner
// fails here, with the file, the line and the component to use instead.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Homes of the look: the design system and the theme built from it.
const _homes = ['lib/core/ui/ds/', 'lib/core/theme/'];

/// Tiles of a calendar coloured by the status of their period: they are not
/// banners or pills, but take the container of the status tone
/// (`scheme.toneContainer(tone)`) as their background.
const toneTiles = {
  // Twelve months of a year with their closing status.
  'lib/features/closing/closing_month_grid.dart',
  // Periods of a regulated form with the state of their submission.
  'lib/features/regforms/regforms_page/regforms_page.dart',
};

/// Semantic container colors painted by hand: a hand-built banner or pill.
/// Selection highlights (`secondaryContainer`, `primaryContainer` and the text
/// on them) do not count here.
final _tintedContainer = RegExp(
  r'\b(colorScheme|scheme)\.'
  r'(errorContainer|onErrorContainer|tertiaryContainer|onTertiaryContainer)\b',
);

/// Files where a tinted container is not a banner, with the reason.
const tintAllowed = {
  // Highlights the found words in the text of a search hit
  // (`TextStyle.backgroundColor`), like a highlighter on paper.
  'lib/features/help/help_page/help_page.dart',
};

/// A status colour faded by hand into a background.
final _fadedStatus = RegExp(
  r'\b(colorScheme|scheme)\.(error|posted|draft|warning|tertiary)'
  r'\.withValues\(',
);

/// The container of a tone used outside the components and the allowed tiles.
final _toneContainer = RegExp(r'\.(toneContainer|onToneContainer)\(');

/// A status color inside a `switch`: a status mapper returns a `StatusTone`,
/// and the color comes from it in one place.
final _statusColour = RegExp(
  r'\b(colorScheme|scheme)\.(error|posted|draft|warning|tertiary)\b(?!\.)|'
  r'\.(toneColor|toneContainer|onToneContainer)\(',
);

/// Calls replaced by the design system, with the replacement.
const _forbiddenCalls = {
  'SnackBar': 'showSnack(context, message, tone:, action:) / SnackHost',
  'SnackBarAction': 'showSnack(..., action: SnackAction(label, onPressed))',
  'CircularProgressIndicator':
      'LoadingIndicator, CompactLoading, CompactAsync, DsSpinner or '
      'BusyButton',
};

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  if (_homes.any(path.startsWith)) return const [];
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, lineOf(src, offset), message));

  for (final MapEntry(key: call, value: instead) in _forbiddenCalls.entries) {
    for (final (at, _) in callsOf(src, call)) {
      report(at, 'raw $call: use $instead');
    }
  }
  for (final m in RegExp(r'\.showSnackBar\(').allMatches(src)) {
    report(m.start, 'showSnackBar by hand: use showSnack / SnackHost');
  }
  for (final m in _tintedContainer.allMatches(src)) {
    if (tintAllowed.contains(path)) break;
    report(
      m.start,
      '${m[2]} by hand: a banner is NoticeBanner(tone:), a status mark '
      'StatusPill / StatusBadge',
    );
  }
  for (final m in _fadedStatus.allMatches(src)) {
    report(
      m.start,
      'faded ${m[2]} as a background: use NoticeBanner / StatusPill or '
      'scheme.toneContainer(tone)',
    );
  }
  if (!toneTiles.contains(path)) {
    for (final m in _toneContainer.allMatches(src)) {
      report(
        m.start,
        '${m[1]} outside the components: use NoticeBanner / StatusPill',
      );
    }
  }
  final switches = RegExp(r'(?<![\w.])switch\s*\(');
  for (final m in switches.allMatches(src)) {
    final close = closingOf(src, m.end - 1);
    final open = src.indexOf('{', close);
    if (open < 0) continue;
    final body = src.substring(open, closingOf(src, open));
    final colour = _statusColour.firstMatch(body);
    if (colour == null) continue;
    report(
      m.start,
      'status → colour map: map the status to a StatusTone (or a '
      'StatusLook) and show it with StatusBadge / StatusPill / '
      'scheme.toneColor(tone)',
    );
  }
  return found;
}

void main() {
  group('scanner', () {
    List<String> messages(String code, {String path = 'lib/features/x.dart'}) =>
        [for (final v in scan(path, code)) v.message];

    test('reports hand-built banners, status maps, snacks, spinners', () {
      expect(
        messages(
          'Container(color: scheme.errorContainer, child: Text("x", '
          'style: TextStyle(color: scheme.onErrorContainer)));',
        ),
        [contains('NoticeBanner'), contains('NoticeBanner')],
      );
      expect(
        messages('BoxDecoration(color: scheme.warning.withValues(alpha: .1));'),
        [contains('NoticeBanner')],
      );
      expect(messages('Material(color: scheme.toneContainer(tone));'), [
        contains('NoticeBanner'),
      ]);
      expect(
        messages('''
          Color c(ColorScheme scheme, S s) => switch (s) {
            S.done => scheme.posted,
            S.failed => scheme.error,
          };'''),
        [contains('StatusTone')],
      );
      expect(
        messages('''
          final c = switch (s) {
            S.ok => theme.colorScheme.toneColor(StatusTone.success),
            _ => null,
          };'''),
        [contains('StatusTone')],
      );
      expect(
        messages(
          'messenger.showSnackBar(SnackBar(content: Text(m), '
          'action: SnackBarAction(label: "a", onPressed: f)));',
        ),
        [contains('showSnack'), contains('showSnack'), contains('showSnack')],
      );
      expect(messages('const Center(child: CircularProgressIndicator());'), [
        contains('LoadingIndicator'),
      ]);
    });

    test('ignores the design system, tones, selections and strings', () {
      expect(
        messages('''
          // Container(color: scheme.errorContainer) in a comment
          final s = 'SnackBar(';
          NoticeBanner(tone: StatusTone.warning, text: t);
          StatusTone tone(S s) => switch (s) {
            S.done => StatusTone.success,
            S.error => StatusTone.error,
          };
          final c = scheme.toneColor(tone(s));
          Material(color: selected ? scheme.secondaryContainer : null);
          Text(e, style: TextStyle(color: scheme.error));
          final x = switch (k) { K.a => scheme.surface, K.b => scheme.outline };
          showSnack(context, 'ok', tone: StatusTone.success);'''),
        isEmpty,
      );
      expect(
        messages(
          'Material(color: scheme.toneContainer(tone));',
          path: 'lib/features/closing/closing_month_grid.dart',
        ),
        isEmpty,
      );
      expect(
        messages(
          'SnackBar(backgroundColor: scheme.errorContainer); '
          'CircularProgressIndicator(strokeWidth: 2);',
          path: 'lib/core/ui/ds/feedback/snack/snack.dart',
        ),
        isEmpty,
      );
    });
  });

  test('banners, statuses and states come from lib/core/ui/ds/', () {
    final violations = [
      for (final (path, source) in libSources()) ...scan(path, source),
    ];
    if (violations.isNotEmpty) {
      fail(
        'Banners, statuses, loading states and snack bars come from '
        'lib/core/ui/ds/:\n${violations.join('\n')}',
      );
    }
  });
}
