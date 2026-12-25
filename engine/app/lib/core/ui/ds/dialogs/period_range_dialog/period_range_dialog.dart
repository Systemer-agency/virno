import 'dart:async';

import 'package:flutter/gestures.dart' show kDoubleTapTimeout;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../format/period.dart';
import '../../../../format/period_range.dart';
import '../../../app_dialog/app_dialog.dart';
import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../grid/grid_style.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../app_dialog/app_dialog.dart';

/// The dialog of a period field (`DsPeriodRangeField`, F4 and its calendar
/// button): the preset periods on the left, a two-month calendar on the right.
/// Returns the chosen period, or `null` if closed without a choice.
///
/// [initial] is the period the field holds (the calendar opens on its first
/// month); [today] is the server's business date, from which «this» and «last»
/// periods are counted; [working] is the month in the top bar («Робочий
/// період»).
Future<PeriodRange?> showPeriodRangeDialog(
  BuildContext context, {
  PeriodRange? initial,
  required DateTime today,
  required Period working,
}) => showAppDialog<PeriodRange>(
  context,
  builder: (_) =>
      PeriodRangeDialog(initial: initial, today: today, working: working),
);

/// A preset period in a list: the entry shows only the name of the period
/// ([PeriodPreset.label]), and its days ([PeriodRange.label], «01.02.2026 —
/// 28.02.2026») are in the entry's tooltip. The same rule applies to the list
/// of the period field (Alt+↓, «▾») and to the presets of [PeriodRangeDialog]
/// (F4), as a column or as chips on a phone: a second line of dates under every
/// name would be noise, and the field shows the days of the chosen period
/// anyway.
Widget withPeriodPresetHint(PeriodRange days, Widget entry) =>
    Tooltip(message: days.label, child: entry);

/// The content of [showPeriodRangeDialog]; self-contained.
///
/// * **A preset period**: one click (Enter on it) takes it and closes the
///   window, so «Минулий місяць» is one choice, not two typed dates.
/// * **The calendar**: the first click on a day starts the period and the
///   second ends it (a day before the start swaps them); a double click on a
///   day takes that one day and closes the window. «Застосувати» (Ctrl+Enter)
///   takes the chosen period.
/// * **The keyboard**: the window opens on the preset that the field holds
///   (else on the first one); ↑ ↓ move between the presets, Tab goes to the
///   calendar, where the arrows move the day and PageUp / PageDown the month,
///   and Enter and Space click the day under the cursor; Esc closes the window
///   without a change.
/// * **A narrow window** (a phone): the presets are above a single month.
class PeriodRangeDialog extends StatefulWidget {
  const PeriodRangeDialog({
    super.key,
    this.initial,
    required this.today,
    required this.working,
  });

  final PeriodRange? initial;
  final DateTime today;
  final Period working;

  /// Key of the ready period [preset]: `period-preset-<name>`, in the
  /// semantics tree `action:period-preset-<name>`.
  static Key presetKey(PeriodPreset preset) =>
      Key('period-preset-${preset.name}');

  /// The key of the cell for [day] (`period-day-2026-03-15`).
  static Key dayKey(DateTime day) => Key('period-day-${_iso(day)}');

  /// The key of the line that shows the chosen period.
  static const summaryKey = Key('period-summary');

  /// Key of «Застосувати».
  static const applyKey = Key('period-apply');

  static String _iso(DateTime d) =>
      '${d.year}-${d.month.toString().padLeft(2, '0')}-'
      '${d.day.toString().padLeft(2, '0')}';

  @override
  State<PeriodRangeDialog> createState() => _PeriodRangeDialogState();
}

class _PeriodRangeDialogState extends State<PeriodRangeDialog> {
  /// The period chosen: the start, and the end once the second day is
  /// clicked (`null` between the two clicks).
  late DateTime? _from = widget.initial?.from;
  late DateTime? _to = widget.initial?.to;

  /// The first month the calendar shows.
  late Period _month = Period.ofDate(widget.initial?.from ?? widget.today);

  /// The day under the keyboard cursor of the calendar.
  late DateTime _cursor = widget.initial?.from ?? widget.today;

  final _grid = FocusNode(debugLabel: 'period-calendar');

  /// The day clicked last, while a second click on it still makes a double click
  /// ([kDoubleTapTimeout]). A timer, not a stopwatch: a widget test moves it, so
  /// the load of the machine does not turn a double click into two.
  DateTime? _lastClicked;
  Timer? _doubleClick;

  /// From this width of the window content, the calendar shows two months side
  /// by side; if narrower, one month under the presets.
  static const _twoMonthsFrom = 2 * _monthWidth + _presetsWidth + _gap * 2;

  /// A day cell, the gap around it included: two months of them stand beside the
  /// presets in a [DialogSize.wide] window.
  static const _day = DsSize.control - DsSpace.xs;
  static const _monthWidth = 7 * _day;

  /// The presets column: names only, with room to spare.
  static const _presetsWidth = DsForm.track + DsSpace.xxl + DsSpace.md;
  static const _gap = DsSpace.xxl;

  static const _weekdays = ['Пн', 'Вт', 'Ср', 'Чт', 'Пт', 'Сб', 'Нд'];

  @override
  void initState() {
    super.initState();
    _grid.addListener(_repaint);
  }

  @override
  void dispose() {
    _doubleClick?.cancel();
    _grid
      ..removeListener(_repaint)
      ..dispose();
    super.dispose();
  }

  void _repaint() => setState(() {});

  PeriodRange? get _chosen {
    final from = _from;
    final to = _to;
    return from == null || to == null ? null : PeriodRange(from, to);
  }

  void _apply([PeriodRange? range]) {
    final r = range ?? _chosen;
    if (r != null) Navigator.of(context).pop(r);
  }

  /// A click on [day] (or Enter on it) sets the start, then the end of the
  /// period; a quick second click on the same day takes just that day
  /// immediately.
  void _click(DateTime day) {
    final double = _lastClicked == day && (_doubleClick?.isActive ?? false);
    _lastClicked = day;
    _doubleClick?.cancel();
    _doubleClick = Timer(kDoubleTapTimeout, () {});
    if (double) {
      _apply(PeriodRange(day, day));
      return;
    }
    setState(() {
      _cursor = day;
      final from = _from;
      if (from == null || _to != null) {
        _from = day;
        _to = null;
      } else if (day.isBefore(from)) {
        _from = day;
        _to = from;
      } else {
        _to = day;
      }
    });
  }

  void _showMonth(Period month) => setState(() => _month = month);

  /// Moves the cursor by [days]; the calendar follows it to its month.
  void _moveCursor(int days) =>
      _setCursor(DateTime(_cursor.year, _cursor.month, _cursor.day + days));

  void _setCursor(DateTime day) {
    setState(() {
      _cursor = day;
      final shown = Period.ofDate(day);
      final last = _twoMonths ? _month.next() : _month;
      if (shown.compareTo(_month) < 0) _month = shown;
      if (shown.compareTo(last) > 0) {
        _month = _twoMonths ? shown.previous() : shown;
      }
    });
  }

  /// Moves the cursor by [months], to the same day of the month or to its last
  /// day.
  void _moveMonths(int months) {
    final first = DateTime(_cursor.year, _cursor.month + months);
    final last = DateTime(first.year, first.month + 1, 0).day;
    _setCursor(
      DateTime(
        first.year,
        first.month,
        _cursor.day > last ? last : _cursor.day,
      ),
    );
  }

  KeyEventResult _onGridKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final hw = HardwareKeyboard.instance;
    if (hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    final run = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowLeft => () => _moveCursor(-1),
      LogicalKeyboardKey.arrowRight => () => _moveCursor(1),
      LogicalKeyboardKey.arrowUp => () => _moveCursor(-7),
      LogicalKeyboardKey.arrowDown => () => _moveCursor(7),
      LogicalKeyboardKey.pageUp => () => _moveMonths(-1),
      LogicalKeyboardKey.pageDown => () => _moveMonths(1),
      LogicalKeyboardKey.enter ||
      LogicalKeyboardKey.numpadEnter ||
      LogicalKeyboardKey.space when event is KeyDownEvent => () => _click(
        _cursor,
      ),
      _ => null,
    };
    if (run == null) return KeyEventResult.ignored;
    run();
    return KeyEventResult.handled;
  }

  /// Whether the window is wide enough for two months beside the presets (set
  /// by the last layout).
  bool _twoMonths = true;

  @override
  Widget build(BuildContext context) {
    final chosen = _chosen;
    final current = chosen == null
        ? null
        : PeriodPreset.of(chosen, widget.today, widget.working);
    return AppDialog(
      key: const Key('period-dialog'),
      semanticsId: 'period',
      title: 'Період',
      size: DialogSize.wide,
      dismissAutofocus: false,
      footer: Text(
        key: PeriodRangeDialog.summaryKey,
        chosen?.label ??
            (_from == null
                ? 'Виберіть початок періоду'
                : 'Виберіть кінець періоду'),
        style: DsText.muted(context),
      ),
      primary: DialogPrimary.button(
        key: PeriodRangeDialog.applyKey,
        onPressed: chosen == null ? null : _apply,
        disabledReason: 'Оберіть період',
        label: const Text('Застосувати'),
      ),
      child: LayoutBuilder(
        builder: (context, box) {
          _twoMonths = box.maxWidth >= _twoMonthsFrom;
          final presets = _presets(context, current, column: _twoMonths);
          final calendar = _calendar(context);
          if (!_twoMonths) {
            return Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                presets,
                const SizedBox(height: DsSpace.lg),
                Center(child: calendar),
              ],
            );
          }
          return Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SizedBox(width: _presetsWidth, child: presets),
              const SizedBox(width: _gap),
              Expanded(child: Center(child: calendar)),
            ],
          );
        },
      ),
    );
  }

  /// The presets: a column of entries (a wide window) or wrapped chips above
  /// the calendar (a phone). Each shows only its name; its days are in its
  /// tooltip ([withPeriodPresetHint]).
  Widget _presets(
    BuildContext context,
    PeriodPreset? current, {
    required bool column,
  }) {
    final first = current ?? PeriodPreset.values.first;
    Widget entry(PeriodPreset p) {
      final range = p.rangeOn(widget.today, widget.working);
      final selected = p == current;
      final Widget button = column
          ? ListTile(
              dense: true,
              selected: selected,
              autofocus: p == first,
              visualDensity: VisualDensity.compact,
              contentPadding: const EdgeInsets.symmetric(
                horizontal: DsSpace.md,
              ),
              shape: RoundedRectangleBorder(
                borderRadius: BorderRadius.circular(
                  DsShape.of(context).radiusControl,
                ),
              ),
              title: Text(p.label),
              onTap: () => _apply(range),
            )
          : ChoiceChip(
              selected: selected,
              autofocus: p == first,
              label: Text(p.label),
              onSelected: (_) => _apply(range),
            );
      // The key is outside the tooltip: the entry is the tile together with its
      // tooltip.
      return withSemanticsId(
        'action:period-preset-${p.name}',
        KeyedSubtree(
          key: PeriodRangeDialog.presetKey(p),
          child: withPeriodPresetHint(range, button),
        ),
      );
    }

    final entries = [for (final p in PeriodPreset.values) entry(p)];
    // A single Tab stop: ↑ ↓ (← →) move between the presets, and Tab goes on to
    // the calendar.
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent ||
            event.logicalKey != LogicalKeyboardKey.tab ||
            HardwareKeyboard.instance.isShiftPressed) {
          return KeyEventResult.ignored;
        }
        _grid.requestFocus();
        return KeyEventResult.handled;
      },
      child: column
          ? Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: entries,
            )
          : Wrap(
              spacing: DsSpace.sm,
              runSpacing: DsSpace.sm,
              children: entries,
            ),
    );
  }

  /// The months with the switch of the month over them.
  Widget _calendar(BuildContext context) {
    final months = [_month, if (_twoMonths) _month.next()];
    // The month switcher is at the ends of the titles: the calendar is as wide
    // as its months.
    return Focus(
      focusNode: _grid,
      onKeyEvent: _onGridKey,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(
            width: months.length * _monthWidth + (months.length - 1) * _gap,
            child: Row(
              children: [
                // Mouse helpers: PageUp / PageDown do it from the keyboard.
                ExcludeFocus(
                  child: ToolbarIconButton(
                    key: const Key('period-month-previous'),
                    tooltip: 'Попередній місяць (PageUp)',
                    icon: DsIcons.chevronLeft,
                    onPressed: () => _showMonth(_month.previous()),
                  ),
                ),
                for (final (i, m) in months.indexed) ...[
                  if (i > 0) const SizedBox(width: _gap),
                  Expanded(
                    child: Text(
                      m.label,
                      key: Key('period-month-$i'),
                      textAlign: TextAlign.center,
                      style: DsText.strong(context),
                    ),
                  ),
                ],
                ExcludeFocus(
                  child: ToolbarIconButton(
                    key: const Key('period-month-next'),
                    tooltip: 'Наступний місяць (PageDown)',
                    icon: DsIcons.chevronRight,
                    onPressed: () => _showMonth(_month.next()),
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: DsSpace.sm),
          Row(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final (i, m) in months.indexed) ...[
                if (i > 0) const SizedBox(width: _gap),
                _monthGrid(context, m),
              ],
            ],
          ),
        ],
      ),
    );
  }

  Widget _monthGrid(BuildContext context, Period month) {
    final lead = month.firstDay.weekday - 1;
    final days = month.lastDay.day;
    final rows = ((lead + days) / 7).ceil();
    return SizedBox(
      width: _monthWidth,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              for (final (i, w) in _weekdays.indexed)
                SizedBox(
                  width: _day,
                  height: _day,
                  child: Center(
                    child: Text(
                      w,
                      style: i >= 5
                          ? DsText.captionMuted(context)
                          : DsText.caption(context),
                    ),
                  ),
                ),
            ],
          ),
          for (var r = 0; r < rows; r++)
            Row(
              children: [
                for (var c = 0; c < 7; c++)
                  SizedBox(
                    width: _day,
                    height: _day,
                    child: switch (r * 7 + c - lead + 1) {
                      final d when d >= 1 && d <= days => _dayCell(
                        context,
                        DateTime(month.year, month.month, d),
                      ),
                      _ => null,
                    },
                  ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _dayCell(BuildContext context, DateTime day) {
    final scheme = Theme.of(context).colorScheme;
    final from = _from;
    final to = _to;
    final isEnd = day == from || day == to;
    final inside =
        from != null && to != null && day.isAfter(from) && day.isBefore(to);
    final today =
        day ==
        DateTime(widget.today.year, widget.today.month, widget.today.day);
    final cursor = _grid.hasFocus && day == _cursor;
    final radius = BorderRadius.circular(DsShape.of(context).radiusControl);
    final label = Text(
      '${day.day}',
      style: DsText.body(context).copyWith(
        color: isEnd
            ? scheme.onPrimary
            : inside
            ? scheme.onSecondaryContainer
            : null,
        fontWeight: today ? DsFontWeight.strong : null,
      ),
    );
    return Padding(
      padding: const EdgeInsets.all(DsSpace.xxs),
      child: Semantics(
        button: true,
        selected: isEnd || inside,
        label: '${day.day}.${day.month}.${day.year}',
        child: Material(
          color: isEnd
              ? scheme.primary
              : inside
              ? scheme.secondaryContainer
              : Colors.transparent,
          shape: RoundedRectangleBorder(
            borderRadius: radius,
            side: cursor
                ? BorderSide(color: scheme.primary, width: DsGrid.cursorWidth)
                : today
                ? BorderSide(color: scheme.outline)
                : BorderSide.none,
          ),
          child: InkWell(
            key: PeriodRangeDialog.dayKey(day),
            borderRadius: radius,
            canRequestFocus: false,
            onTap: () => _click(day),
            child: Center(child: label),
          ),
        ),
      ),
    );
  }
}
