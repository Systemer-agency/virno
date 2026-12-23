// Matchers for harnesses: what a test checks instead of `findsOneWidget`. A
// mismatch names the harness and lists the text it does show, so a failing
// check says what is on the screen.
import 'package:flutter_test/flutter_test.dart';

import 'core.dart';

/// The harness shows [text] exactly [times] times (at least once if [times] is
/// `null`). `expect(screen, showsText('Документ проведено'))` replaces
/// `expect(find.text('Документ проведено'), findsOneWidget)`.
Matcher showsText(String text, {int? times = 1}) =>
    _TextMatcher(text, times, contains: false);

/// The harness does not show [text] (`findsNothing`).
Matcher hidesText(String text) => _TextMatcher(text, 0, contains: false);

/// Some text of the harness contains [part] [times] times (at least once if
/// [times] is `null`); the harness counterpart of `find.textContaining`.
Matcher showsTextContaining(String part, {int? times = 1}) =>
    _TextMatcher(part, times, contains: true);

/// No text of the harness contains [part].
Matcher hidesTextContaining(String part) =>
    _TextMatcher(part, 0, contains: true);

/// The harness has the tooltip [message] [times] times (at least once if
/// [times] is `null`), found with `tooltipFinder`, so a tooltip kept out of the
/// semantics tree counts too.
Matcher showsTooltip(String message, {int? times = 1}) =>
    _TooltipMatcher(message, times);

/// The harness has no tooltip [message].
Matcher hidesTooltip(String message) => _TooltipMatcher(message, 0);

/// The harness's component is in the tree (`findsOneWidget` on its key).
const Matcher isShown = _PresenceMatcher(true);

/// The harness's component is not in the tree (`findsNothing`).
const Matcher isNotShown = _PresenceMatcher(false);

String _times(int? n) => switch (n) {
  null => 'хоча б раз',
  0 => 'жодного разу',
  1 => 'рівно раз',
  _ => 'рівно $n разів',
};

class _TextMatcher extends Matcher {
  const _TextMatcher(this.text, this.times, {required this.contains});

  final String text;
  final int? times;
  final bool contains;

  int _count(Harness h) =>
      contains ? h.countTextContaining(text) : h.countText(text);

  @override
  bool matches(Object? item, Map<Object?, Object?> matchState) {
    if (item is! Harness) return false;
    if (!item.exists) return times == 0;
    final n = _count(item);
    return times == null ? n > 0 : n == times;
  }

  @override
  Description describe(Description description) => description.add(
    '${contains ? 'текст, що містить' : 'текст'} «$text» ${_times(times)}',
  );

  @override
  Description describeMismatch(
    Object? item,
    Description mismatchDescription,
    Map<Object?, Object?> matchState,
    bool verbose,
  ) {
    if (item is! Harness) return mismatchDescription.add('це не харнес');
    if (!item.exists) {
      return mismatchDescription.add(
        'не знайдено ${item.description}${item.absentHint()}',
      );
    }
    return mismatchDescription.add(
      'у ${item.description} знайдено ${_count(item)} раз(и); '
      'видно: ${shortList(item.texts)}',
    );
  }
}

class _TooltipMatcher extends Matcher {
  const _TooltipMatcher(this.message, this.times);

  final String message;
  final int? times;

  @override
  bool matches(Object? item, Map<Object?, Object?> matchState) {
    if (item is! Harness) return false;
    if (!item.exists) return times == 0;
    final n = item.countTooltip(message);
    return times == null ? n > 0 : n == times;
  }

  @override
  Description describe(Description description) =>
      description.add('підказку «$message» ${_times(times)}');

  @override
  Description describeMismatch(
    Object? item,
    Description mismatchDescription,
    Map<Object?, Object?> matchState,
    bool verbose,
  ) {
    if (item is! Harness) return mismatchDescription.add('це не харнес');
    if (!item.exists) {
      return mismatchDescription.add('не знайдено ${item.description}');
    }
    return mismatchDescription.add(
      'у ${item.description} знайдено ${item.countTooltip(message)} раз(и)',
    );
  }
}

class _PresenceMatcher extends Matcher {
  const _PresenceMatcher(this.present);

  final bool present;

  @override
  bool matches(Object? item, Map<Object?, Object?> matchState) =>
      item is Harness && item.exists == present;

  @override
  Description describe(Description description) =>
      description.add(present ? 'показано' : 'не показано');

  @override
  Description describeMismatch(
    Object? item,
    Description mismatchDescription,
    Map<Object?, Object?> matchState,
    bool verbose,
  ) {
    if (item is! Harness) return mismatchDescription.add('це не харнес');
    return mismatchDescription.add(
      present
          ? 'не знайдено ${item.description}${item.absentHint()}'
          : '${item.description} є на екрані',
    );
  }
}
