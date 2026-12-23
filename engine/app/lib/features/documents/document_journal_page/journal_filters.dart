import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/overflow_text/overflow_text.dart';

/// How the date filter of the journal is chosen.
enum JournalDateMode {
  /// Follows the working period of the top bar.
  period('Робочий період'),

  /// Dates set by hand; kept in `ui.prefs` and not reset by the top bar.
  custom('Довільний');

  const JournalDateMode(this.label);
  final String label;
}

/// Saved date filter of a journal: `journal.filter.<type або all>` =
/// `{"mode": "period"|"custom", "from": …, "to": …}`.
typedef JournalFilter = ({JournalDateMode mode, String? from, String? to});

JournalFilter? parseJournalFilter(Object? json) {
  if (json is! Map) return null;
  final mode = json['mode'] == 'custom'
      ? JournalDateMode.custom
      : JournalDateMode.period;
  String? date(Object? v) => v is String && Fmt.parseIso(v) != null ? v : null;
  final from = date(json['from']);
  final to = date(json['to']);
  if (mode == JournalDateMode.custom && (from == null || to == null)) {
    return null;
  }
  return (mode: mode, from: from, to: to);
}

/// The journal filters: the type, the dates and how they are chosen, the status
/// and the search. The page keeps their values.
///
/// In a phone window (`DsBreakpoint.isCompactWindow`, upright or sideways) they
/// fold under the button «Відбір», with a line beside it showing what is
/// chosen. Open, they take five lines at 390 px and two on a phone held
/// landscape, which is most of the journal's height. The button opens and folds
/// them; a wider window always shows them.
class JournalFilterBar extends StatefulWidget {
  const JournalFilterBar({
    super.key,
    required this.types,
    required this.type,
    required this.onType,
    required this.from,
    required this.to,
    required this.onDates,
    required this.mode,
    required this.onMode,
    required this.status,
    required this.onStatus,
    required this.search,
    required this.onSearch,
    required this.searchList,
    this.allTypes = 'Усі види',
  });

  final List<DocumentTypeMeta> types;

  /// The «every type» entry of «Вид документа»: it reads «Усі види, що
  /// проводяться» when the journal of a section shows only the types that are
  /// posted.
  final String allTypes;
  final String? type;
  final ValueChanged<String?> onType;
  final String from;
  final String to;

  /// Called for a date typed by hand, with only the one that changed.
  final void Function({String? from, String? to}) onDates;
  final JournalDateMode mode;
  final ValueChanged<JournalDateMode> onMode;
  final DocStatus? status;
  final ValueChanged<DocStatus?> onStatus;
  final TextEditingController search;
  final ValueChanged<String> onSearch;

  /// The table the search filters: ↓ and Enter of the search go there.
  final FocusNode searchList;

  /// Key of «Відбір» (the window of a phone).
  static const toggleKey = Key('journal-filter-toggle');

  /// Key of the line beside «Відбір» that shows what is chosen.
  static const summaryKey = Key('journal-filter-summary');

  /// The width of «Період» in a wide window: a field of two tracks of the
  /// form grid (`DsForm.spanM`), as in the parameters of a report.
  static const double periodWidth = DsForm.spanM * DsForm.track + DsForm.gap;

  @override
  State<JournalFilterBar> createState() => _JournalFilterBarState();
}

class _JournalFilterBarState extends State<JournalFilterBar> {
  /// The filters are open under «Відбір» (the window of a phone).
  bool _open = false;

  /// The ends of the period changed in this turn of the event loop. A ready
  /// period («Минулий місяць») sets both, and the journal reads its rows once
  /// for the pair rather than once per end.
  String? _newFrom;
  String? _newTo;
  bool _datesPending = false;

  /// Handles an end of «Період» typed or chosen ([DsPeriodRangeField]).
  void _onPeriod(String field, Object? value, {required bool commit}) {
    if (value == null || !commit) return;
    final v = value.toString();
    if (field == 'from') {
      _newFrom = v;
    } else {
      _newTo = v;
    }
    if (_datesPending) return;
    _datesPending = true;
    scheduleMicrotask(() {
      _datesPending = false;
      final from = _newFrom == widget.from ? null : _newFrom;
      final to = _newTo == widget.to ? null : _newTo;
      _newFrom = null;
      _newTo = null;
      if (!mounted || (from == null && to == null)) return;
      widget.onDates(from: from, to: to);
    });
  }

  /// What is chosen, in one line: «Усі види · 01.03.2026–31.03.2026 ·
  /// Чернетки · «пошук»».
  String _summary() {
    final type = widget.type;
    final typeLabel = type == null
        ? widget.allTypes
        : widget.types
                  .where((t) => t.code == type)
                  .map((t) => t.labelPlural)
                  .firstOrNull ??
              'Інший вид';
    final search = widget.search.text.trim();
    return [
      typeLabel,
      '${Fmt.date(widget.from)}–${Fmt.date(widget.to)}',
      if (widget.status case final s?)
        s == DocStatus.draft ? 'Чернетки' : 'Проведені',
      if (search.isNotEmpty) '«$search»',
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final compact = DsBreakpoint.isCompactWindow(MediaQuery.sizeOf(context));
    if (!compact) return _filters(context, fill: false);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(
          children: [
            // `action:journal-filter` for the driver and the scripts
            Semantics(
              identifier: 'action:journal-filter',
              child: OutlinedButton.icon(
                key: JournalFilterBar.toggleKey,
                onPressed: () => setState(() => _open = !_open),
                icon: Icon(_open ? Icons.expand_less : Icons.filter_list),
                label: const Text('Відбір'),
              ),
            ),
            const SizedBox(width: DsSpace.md),
            Expanded(
              child: ListenableBuilder(
                listenable: widget.search,
                builder: (context, _) => Text(
                  _summary(),
                  key: JournalFilterBar.summaryKey,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
            ),
          ],
        ),
        if (_open) ...[
          const SizedBox(height: DsSpace.md),
          _filters(context, fill: true),
        ],
      ],
    );
  }

  /// Builds the filters. With [fill], the type and the search take the whole
  /// line (a phone).
  Widget _filters(BuildContext context, {required bool fill}) {
    final type = widget.type;
    final types = widget.types;
    return Wrap(
      spacing: 12,
      runSpacing: 8,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        SizedBox(
          width: fill ? double.infinity : 320,
          child: DsDropdownField<String?>(
            key: const Key('type-filter'),
            value: type,
            label: 'Вид документа',
            items: [
              DropdownMenuItem<String?>(
                value: null,
                child: Text(widget.allTypes),
              ),
              for (final t in types)
                DropdownMenuItem<String?>(
                  value: t.code,
                  // The whole name in a tooltip only when it is cut.
                  child: OverflowText(t.labelPlural),
                ),
              // Metadata not loaded yet (or unknown type in the URL): no
              // code on the screen («fop_declaration»).
              if (type != null && !types.any((t) => t.code == type))
                DropdownMenuItem<String?>(
                  value: type,
                  child: Text(types.isEmpty ? 'Завантаження…' : 'Інший вид'),
                ),
            ],
            onChanged: widget.onType,
          ),
        ),
        // «Період» works as in the parameters of a report: both dates in one
        // frame, short forms «03.2026», «1кв2026», F4 for the period window,
        // Alt+↓ for the ready periods. The ends keep `field:from` and
        // `field:to`.
        SizedBox(
          width: fill ? double.infinity : JournalFilterBar.periodWidth,
          child: DsPeriodRangeField(
            key: const ValueKey('journal-period'),
            from: const FieldMeta(
              name: 'from',
              label: 'З',
              kind: FieldKind.date,
            ),
            to: const FieldMeta(name: 'to', label: 'По', kind: FieldKind.date),
            fromValue: widget.from,
            toValue: widget.to,
            onChanged: _onPeriod,
          ),
        ),
        Tooltip(
          message:
              '«Робочий період» — відбір за періодом верхньої '
              'панелі; «Довільний» — свої дати, їх не змінює '
              'перемикання періоду',
          child: AppSegmented<JournalDateMode>(
            key: const Key('journal-date-mode'),
            segments: [
              for (final m in JournalDateMode.values)
                AppSegment(m, m.label, key: Key('journal-mode-${m.name}')),
            ],
            selected: widget.mode,
            onChanged: widget.onMode,
          ),
        ),
        AppSegmented<DocStatus?>(
          segments: const [
            AppSegment(null, 'Усі'),
            AppSegment(DocStatus.draft, 'Чернетки'),
            AppSegment(DocStatus.posted, 'Проведені'),
          ],
          selected: widget.status,
          onChanged: widget.onStatus,
        ),
        SizedBox(
          width: fill ? double.infinity : 260,
          child: DsSearchField(
            key: const Key('journal-search'),
            controller: widget.search,
            onChanged: widget.onSearch,
            list: widget.searchList,
            label: 'Пошук',
            hint: 'Номер, контрагент, коментар',
          ),
        ),
      ],
    );
  }
}

/// «Записаний документ … не входить у відбір …» with the actions.
class JournalOutsideStrip extends StatelessWidget {
  const JournalOutsideStrip({
    super.key,
    required this.text,
    required this.showLabel,
    required this.canWiden,
    required this.onShow,
    required this.onWiden,
    required this.onClose,
  });

  final String text;
  final String showLabel;
  final bool canWiden;
  final VoidCallback onShow;
  final VoidCallback onWiden;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('journal-outside-strip'),
    tone: StatusTone.info,
    icon: Icons.filter_alt_off_outlined,
    text: text,
    actions: [
      TextButton(
        key: const Key('journal-outside-show'),
        onPressed: onShow,
        child: Text(showLabel),
      ),
      if (canWiden)
        TextButton(
          key: const Key('journal-outside-widen'),
          onPressed: onWiden,
          child: const Text('Розширити відбір'),
        ),
    ],
    onClose: onClose,
  );
}
