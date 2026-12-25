import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../format/formatters.dart';
import '../../../../format/period.dart';
import '../../../app_dialog/app_dialog.dart';
import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_tokens.dart';
import '../app_dialog/app_dialog.dart';

/// The client's only month picker: for the working period in the top bar, a
/// month field (F4) and the start of accounting in the setup wizard.
///
/// It has a year switcher in the header (also PageUp / PageDown) and the twelve
/// months, with [initial] focused: arrows move between months, Enter chooses,
/// Esc closes with `null`. With [today] (`YYYY-MM-DD`, the server's business
/// date) it also offers «Поточний місяць», the month in which new documents are
/// dated.
Future<Period?> showMonthPicker(
  BuildContext context,
  Period initial, {
  String? today,
}) => showAppDialog<Period>(
  context,
  builder: (_) => MonthPickerDialog(initial: initial, today: today),
);

/// Content of [showMonthPicker]; self-contained.
class MonthPickerDialog extends StatefulWidget {
  const MonthPickerDialog({super.key, required this.initial, this.today});

  final Period initial;
  final String? today;

  @override
  State<MonthPickerDialog> createState() => _MonthPickerDialogState();
}

class _MonthPickerDialogState extends State<MonthPickerDialog> {
  late int _year = widget.initial.year;

  /// The months' buttons keep their focus nodes across years, so the focus
  /// stays on the same month when PageUp / PageDown switches the year.
  final _months = List.generate(12, (m) => FocusNode(debugLabel: 'month-$m'));

  /// Months per row of the grid.
  static const _columns = 3;

  @override
  void dispose() {
    for (final n in _months) {
      n.dispose();
    }
    super.dispose();
  }

  void _shift(int years) {
    final focused = _months.indexWhere((n) => n.hasFocus);
    setState(() => _year += years);
    if (focused < 0) return;
    // The button is rebuilt (filled ↔ outlined): focus it again.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _months[focused].requestFocus();
    });
  }

  @override
  Widget build(BuildContext context) {
    final day = Fmt.parseIso(widget.today);
    final current = day == null ? null : Period.ofDate(day);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.pageUp): () => _shift(-1),
        const SingleActivator(LogicalKeyboardKey.pageDown): () => _shift(1),
      },
      child: AppDialog(
        key: const Key('month-picker'),
        semanticsId: 'month',
        size: DialogSize.small,
        title: Row(
          children: [
            ToolbarIconButton(
              key: const Key('month-picker-previous'),
              tooltip: 'Попередній рік (PageUp)',
              icon: DsIcons.chevronLeft,
              onPressed: () => _shift(-1),
            ),
            Expanded(
              child: Text(
                '$_year',
                key: const Key('month-picker-year'),
                textAlign: TextAlign.center,
              ),
            ),
            ToolbarIconButton(
              key: const Key('month-picker-next'),
              tooltip: 'Наступний рік (PageDown)',
              icon: DsIcons.chevronRight,
              onPressed: () => _shift(1),
            ),
          ],
        ),
        dismissAutofocus: false,
        actions: [
          if (current != null)
            withSemanticsId(
              'action:period-current',
              TextButton.icon(
                key: const Key('period-current'),
                onPressed: () => Navigator.of(context).pop(current),
                icon: const Icon(DsIcons.calendarDay),
                label: Text('Поточний місяць (${current.label})'),
              ),
            ),
        ],
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (var row = 0; row < 12 ~/ _columns; row++) ...[
              if (row > 0) const SizedBox(height: DsSpace.sm),
              Row(
                children: [
                  for (var col = 0; col < _columns; col++) ...[
                    if (col > 0) const SizedBox(width: DsSpace.sm),
                    Expanded(
                      child: _month(
                        context,
                        Period(_year, row * _columns + col + 1),
                      ),
                    ),
                  ],
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _month(BuildContext context, Period p) {
    final label = Text(Period.monthNames[p.month - 1]);
    // Use the year shown now, not the one the button was built for: an Enter
    // right after PageUp arrives before the grid is rebuilt.
    void choose() => Navigator.of(context).pop(Period(_year, p.month));
    return withSemanticsId(
      'action:month-${p.month}',
      _monthButton(p, label, choose),
    );
  }

  Widget _monthButton(Period p, Widget label, VoidCallback choose) {
    return p == widget.initial
        ? FilledButton(
            key: Key('month-${p.month}'),
            focusNode: _months[p.month - 1],
            autofocus: true,
            onPressed: choose,
            child: label,
          )
        : OutlinedButton(
            key: Key('month-${p.month}'),
            focusNode: _months[p.month - 1],
            onPressed: choose,
            child: label,
          );
  }
}
