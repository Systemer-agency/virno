import 'package:material_ui/material_ui.dart';

import '../../../core/format/period.dart';
import '../../../core/format/plural.dart';
import '../../../core/ui/ds/ds.dart';
import '../../closing/closing_models.dart';

/// How the working month stands, in one sentence, from what the server says of
/// it: its closing, the errors of its diagnostics and the documents not posted.
@immutable
class MonthSentence {
  const MonthSentence._(this.text, {this.checked = false});

  /// [unposted] is `null` while it is not known (or not for the user to see).
  factory MonthSentence.of(ClosingMonth month, {int? unposted}) {
    final name = Period.monthNames[month.period.month - 1];
    if (month.hasErrors) {
      final count = counted(
        month.counts.errors,
        'помилка',
        'помилки',
        'помилок',
      );
      return MonthSentence._('$name ще не сходиться: $count.');
    }
    return switch (month.status) {
      ClosingMonthStatus.beforeStart => MonthSentence._(
        '$name передує початку обліку.',
      ),
      ClosingMonthStatus.needsReclose => MonthSentence._(
        '$name змінено після закриття. Закрийте його ще раз.',
      ),
      ClosingMonthStatus.closed when month.counts.warnings > 0 => MonthSentence._(
        '$name закрито. Лишилося '
        '${counted(month.counts.warnings, 'попередження', 'попередження', 'попереджень')}.',
        checked: true,
      ),
      ClosingMonthStatus.closed when unposted == 0 => MonthSentence._(
        '$name закрито. Усе вірно.',
        checked: true,
      ),
      ClosingMonthStatus.closed => MonthSentence._(
        '$name закрито.',
        checked: true,
      ),
      ClosingMonthStatus.open => MonthSentence._(switch (unposted) {
        null => '$name відкрито.',
        0 => '$name відкрито. Усі документи проведено.',
        final n =>
          '$name відкрито. Лишилося провести '
              '${counted(n, 'документ', 'документи', 'документів')}.',
      }),
    };
  }

  final String text;

  /// The month is closed: it has been checked, and the check mark stands beside
  /// the sentence.
  final bool checked;
}

/// The sentence at the head of the closing card, with the large check mark of a
/// month that is closed; the mark is written when the month becomes closed.
class MonthSentenceBand extends StatelessWidget {
  const MonthSentenceBand({
    super.key,
    required this.sentence,
    required this.child,
  });

  final MonthSentence sentence;

  /// What stands under the sentence.
  final Widget child;

  static const double _mark = 96;
  static const double _smallMark = 56;

  /// The width of the card that has room for the large mark.
  static const double _markFrom = 400;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => Row(
      children: [
        if (sentence.checked) ...[
          CheckMark(
            size: box.maxWidth < _markFrom ? _smallMark : _mark,
            writes: true,
          ),
          const SizedBox(width: DsSpace.lg),
        ],
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Semantics(
                header: true,
                child: Text(
                  sentence.text,
                  key: const Key('dash-sentence'),
                  style: DsText.headline(context),
                ),
              ),
              const SizedBox(height: DsSpace.xs),
              child,
            ],
          ),
        ),
      ],
    ),
  );
}
