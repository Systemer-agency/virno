import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../format/formatters.dart';
import '../../../../format/period_range.dart';
import '../../../../models/meta.dart';
import '../../../fields/field_editor/field_editor.dart';
import '../../buttons/arrow_menu/arrow_menu.dart';
import '../../dialogs/period_range_dialog/period_range_dialog.dart';
import '../../icons/ds_icons.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../field_button/field_button.dart';
import '../field_style.dart';

/// Called when one end of the period changes. [field] is the name of that end's
/// date field (`from`, `to`), [value] its wire value (`YYYY-MM-DD` or `null`),
/// and [commit] works as in `FieldEditor`.
typedef PeriodRangeChanged = void Function(
  String field,
  Object? value, {
  required bool commit,
});

/// The field «Період»: one frame «01.03.2026 — 31.03.2026» for the two date
/// fields [from] and [to] that the server takes (`PeriodParams` of reports,
/// `doc.repost`).
///
/// * **Typing.** Each end is the client's ordinary date field (`FieldEditor`
///   with a [PeriodPart]): the same short forms, `+`, `-`, `т`, and no typed
///   digit is lost. Tab and Enter go from the start to the end and onward. A
///   short period typed into either end sets both: `03.2026` means March,
///   `1кв2026` the first quarter, `2026` the year ([parsePeriodShorthand]).
/// * **F4** and the calendar button open the period window, with preset periods
///   and a two-month calendar ([showPeriodRangeDialog]).
/// * **Alt+↓** and the «▾» button open only the list of preset periods
///   ([PeriodPreset]), where «Минулий місяць» is a single choice.
/// * The ends keep their own identifiers (`field:from`, `field:to`), so a test,
///   the driver and the assistant read and type each of them as a separate
///   field.
///
/// A start after the end is reported under the frame immediately; the server
/// still checks it when it builds the report.
class DsPeriodRangeField extends StatefulWidget {
  const DsPeriodRangeField({
    super.key,
    required this.from,
    required this.to,
    required this.fromValue,
    required this.toValue,
    required this.onChanged,
    this.label = defaultLabel,
    this.errorText,
    this.helperText,
    this.readOnly = false,
    this.autofocus = false,
    this.selectOnAutofocus = false,
    this.fromFocusNode,
    this.toFocusNode,
  });

  /// The label of the frame.
  static const defaultLabel = 'Період';

  /// The text under the frame for a start after the end.
  static const startAfterEnd = 'Початок періоду пізніший за кінець';

  /// Key of the button «▾» (the ready periods).
  static const presetsKey = Key('period-presets');

  /// Key of the calendar button (the window of the period).
  static const calendarKey = Key('period-calendar');

  /// Key of the [preset] entry in the list of preset periods.
  static Key menuKey(PeriodPreset preset) => Key('period-menu-${preset.name}');

  /// The date fields of the start and of the end.
  final FieldMeta from;
  final FieldMeta to;

  /// Their wire values (`YYYY-MM-DD`).
  final Object? fromValue;
  final Object? toValue;

  final PeriodRangeChanged onChanged;
  final String label;

  /// The error message of a failed run, shown under the frame (from the server,
  /// for either end).
  final String? errorText;
  final String? helperText;
  final bool readOnly;

  /// The start takes the focus when the form appears.
  final bool autofocus;
  final bool selectOnAutofocus;

  /// The focus nodes of the start and end text fields (a form moves the focus
  /// to an end that has an error).
  final FocusNode? fromFocusNode;
  final FocusNode? toFocusNode;

  /// Whether either end is required.
  bool get required => from.required || to.required;

  @override
  State<DsPeriodRangeField> createState() => _DsPeriodRangeFieldState();
}

class _DsPeriodRangeFieldState extends State<DsPeriodRangeField> {
  /// Room for the caret after the start text. The text field lays its text out
  /// in a width that much smaller than its own (the caret and its gap), so the
  /// start is made that much wider than its date.
  static const _caret = DsSpace.xs;

  /// A sample date for measuring the width: the digits of the font all have one
  /// width, so every date is as wide as this one.
  static const _sampleDate = '00.00.0000';

  /// «Формат дати» of the text being typed into an end, by end.
  final _typing = <bool, String>{};
  bool _focused = false;

  DsPeriodRangeField get w => widget;

  PeriodRange? get _range {
    final from = Fmt.parseIso(w.fromValue?.toString());
    final to = Fmt.parseIso(w.toValue?.toString());
    return from == null || to == null ? null : PeriodRange(from, to);
  }

  /// The start as just set by the start end or by a short period, before the
  /// form has rebuilt the frame with it, so that a short date typed into the
  /// end right after it is completed from its month. Valid while [_startSet] is
  /// `true` (`null` is then an empty start); otherwise the start is [widget]'s.
  Object? _start;
  bool _startSet = false;

  DateTime? _startDate() =>
      Fmt.parseIso((_startSet ? _start : w.fromValue)?.toString());

  void _startNow(Object? value) {
    _start = value;
    _startSet = true;
  }

  @override
  void didUpdateWidget(DsPeriodRangeField old) {
    super.didUpdateWidget(old);
    // The form now shows its own start value (the one just set, or a different
    // one).
    if (w.fromValue != old.fromValue) _startSet = false;
  }

  void _set(PeriodRange range) {
    _startNow(range.fromIso);
    w.onChanged(w.from.name, range.fromIso, commit: true);
    w.onChanged(w.to.name, range.toIso, commit: true);
  }

  void _setTyping(bool start, String? error) {
    final had = _typing[start];
    if (had == error) return;
    setState(() {
      if (error == null) {
        _typing.remove(start);
      } else {
        _typing[start] = error;
      }
    });
  }

  /// Opens the period window (F4, the calendar button).
  Future<void> _pick() async {
    if (w.readOnly) return;
    final range = await showPeriodRangeDialog(
      context,
      initial: _range,
      today: businessTodayOf(context),
      working: workingPeriodOf(context),
    );
    if (range != null && mounted) _set(range);
  }

  /// Opens the list of preset periods (Alt+↓, «▾») under the frame.
  Future<void> _presets() async {
    if (w.readOnly) return;
    final box = context.findRenderObject();
    final overlay = Overlay.of(context).context.findRenderObject();
    if (box is! RenderBox || overlay is! RenderBox) return;
    final at = Rect.fromPoints(
      box.localToGlobal(box.size.bottomLeft(Offset.zero), ancestor: overlay),
      box.localToGlobal(box.size.bottomRight(Offset.zero), ancestor: overlay),
    );
    final today = businessTodayOf(context);
    final working = workingPeriodOf(context);
    final current = switch (_range) {
      final r? => PeriodPreset.of(r, today, working),
      null => null,
    };
    final chosen = await showMenu<PeriodPreset>(
      context: context,
      position: RelativeRect.fromRect(at, Offset.zero & overlay.size),
      // ↑ ↓ walk the periods on the web too, from the current one
      // ([ArrowMenu]; the arrows of the web scroll by default)
      items: [
        ArrowMenu<PeriodPreset>(
          initialValue: current,
          entries: [
            for (final p in PeriodPreset.values)
              PopupMenuItem(
                key: DsPeriodRangeField.menuKey(p),
                value: p,
                child: Semantics(
                  identifier: 'action:period-preset-${p.name}',
                  // Only the name here, the days go in the hint; the hint is as
                  // wide as the entry, not just its name.
                  child: withPeriodPresetHint(
                    p.rangeOn(today, working),
                    SizedBox(width: double.infinity, child: Text(p.label)),
                  ),
                ),
              ),
          ],
        ),
      ],
    );
    if (chosen != null && mounted) _set(chosen.rangeOn(today, working));
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.arrowDown ||
        !HardwareKeyboard.instance.isAltPressed) {
      return KeyEventResult.ignored;
    }
    unawaited(_presets());
    return KeyEventResult.handled;
  }

  /// The width of the start: that of its date (or of its hint while it is
  /// empty) plus the caret, and no wider. A fixed width for «ДД.ММ.РРРР» would
  /// leave a gap after the date, with the dash closer to the end than to the
  /// start. Measured in the style the text field types in (Material 3:
  /// `bodyLarge`), at the screen's text scale.
  double _startWidth(BuildContext context) {
    final empty = (w.fromValue?.toString() ?? '').isEmpty;
    final painter = TextPainter(
      text: TextSpan(
        text: empty && !w.readOnly ? dateInputHint : _sampleDate,
        style: Theme.of(context).textTheme.bodyLarge,
      ),
      textDirection: TextDirection.ltr,
      textScaler: MediaQuery.textScalerOf(context),
      maxLines: 1,
    )..layout();
    final width = painter.width;
    painter.dispose();
    return width.ceilToDouble() + _caret;
  }

  Widget _end(FieldMeta meta, Object? value, FocusNode? focus, bool start) =>
      FieldEditor(
        meta: meta,
        value: value,
        readOnly: w.readOnly,
        autofocus: start && w.autofocus,
        selectOnAutofocus: w.selectOnAutofocus,
        focusNode: focus,
        onChanged: (v, _, {required commit}) {
          if (start) _startNow(v);
          w.onChanged(meta.name, v, commit: commit);
        },
        periodPart: PeriodPart(
          start: start,
          onRange: _set,
          onPick: () => unawaited(_pick()),
          onError: (e) => _setTyping(start, e),
          // `15` typed into the end means the 15th of the start's month.
          reference: start ? null : _startDate,
        ),
      );

  @override
  Widget build(BuildContext context) {
    final range = _range;
    final typing = _typing[true] ?? _typing[false];
    final reversed = range != null && range.from.isAfter(range.to);
    final empty =
        (w.fromValue?.toString() ?? '').isEmpty ||
        (w.toValue?.toString() ?? '').isEmpty;
    var decoration = DsFieldStyle.labelled(
      context,
      w.required ? '${w.label} *' : w.label,
      InputDecoration(
        helperText: w.helperText,
        errorText:
            typing ??
            w.errorText ??
            (reversed ? DsPeriodRangeField.startAfterEnd : null),
        suffixIcon: w.readOnly
            ? null
            : DsFieldActions(
                children: [
                  DsFieldButton(
                    id: 'period-presets',
                    key: DsPeriodRangeField.presetsKey,
                    tooltip: 'Готові періоди',
                    shortcut: const SingleActivator(
                      LogicalKeyboardKey.arrowDown,
                      alt: true,
                    ),
                    icon: DsIcons.caretDown,
                    onPressed: () => unawaited(_presets()),
                  ),
                  DsFieldButton(
                    id: 'period-calendar',
                    key: DsPeriodRangeField.calendarKey,
                    tooltip: 'Календар',
                    shortcut: const SingleActivator(LogicalKeyboardKey.f4),
                    icon: DsIcons.calendarRange,
                    onPressed: () => unawaited(_pick()),
                  ),
                ],
              ),
      ),
    );
    if (w.required && empty && !w.readOnly) {
      decoration = DsFieldStyle.requiredEmpty(context, decoration);
    }
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onFocusChange: (f) => setState(() => _focused = f),
      onKeyEvent: _onKey,
      child: InputDecorator(
        isFocused: _focused,
        isEmpty: false,
        decoration: decoration,
        // The dates sit side by side as one line «01.03.2026 — 31.03.2026» in
        // the line box of a field (so the frame is as high as every field). The
        // start is as wide as its date, and the dash sits midway between the
        // dates (the caret room after the start is added after the dash too).
        // The end stretches to the buttons, so a click anywhere after the dash
        // goes into the end, not into empty space.
        child: SizedBox(
          height: DsLineHeight.body,
          child: Row(
            children: [
              SizedBox(
                width: _startWidth(context),
                child: _end(w.from, w.fromValue, w.fromFocusNode, true),
              ),
              Padding(
                padding: const EdgeInsets.only(
                  left: DsSpace.sm,
                  right: DsSpace.sm + _caret,
                ),
                // In the line box of the field, like the dates beside it: the
                // theme style is taller than the box.
                child: Text(
                  '—',
                  style: DsText.muted(context),
                  strutStyle: const StrutStyle(
                    height: 1,
                    leading: 0,
                    forceStrutHeight: true,
                    fontSize: DsLineHeight.body,
                  ),
                ),
              ),
              Expanded(child: _end(w.to, w.toValue, w.toFocusNode, false)),
            ],
          ),
        ),
      ),
    );
  }
}
