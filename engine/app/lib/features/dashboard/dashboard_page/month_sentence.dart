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

/// The sentence at the head of the dashboard. A month that is closed gets the
/// green tile of the page with the check mark on it; it is written when the month
/// becomes closed.
class MonthSentenceBand extends StatelessWidget {
  const MonthSentenceBand({
    super.key,
    required this.sentence,
    required this.child,
  });

  final MonthSentence sentence;

  /// What stands under the sentence.
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final checked = sentence.checked;
    final style = DsText.headline(context);
    return AnimatedContainer(
      duration: DsMotion.of(context, DsDuration.tab),
      decoration: BoxDecoration(
        color: checked
            ? colors.brandGround
            : colors.brandGround.withValues(alpha: 0),
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      ),
      margin: checked
          ? const EdgeInsets.fromLTRB(
              DsSpace.xl,
              DsSpace.xs,
              DsSpace.xl,
              DsSpace.lg,
            )
          : EdgeInsets.zero,
      padding: checked
          ? const EdgeInsets.all(DsSpace.xl)
          : const EdgeInsets.fromLTRB(DsSpace.xl, 0, DsSpace.xl, DsSpace.xl),
      child: Row(
        children: [
          Expanded(
            child: DefaultTextStyle.merge(
              style: checked ? TextStyle(color: colors.onBrandGround) : null,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Semantics(
                    header: true,
                    child: Text(
                      sentence.text,
                      key: const Key('dash-sentence'),
                      style: checked
                          ? style.copyWith(color: colors.onBrandGround)
                          : style,
                    ),
                  ),
                  const SizedBox(height: DsSpace.xs),
                  child,
                ],
              ),
            ),
          ),
          if (checked) ...[
            const SizedBox(width: DsSpace.xl),
            CheckMark(
              size: DsSize.iconXl * 2,
              color: colors.brandGroundCheck,
              writes: true,
            ),
          ],
        ],
      ),
    );
  }
}
