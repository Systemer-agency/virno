import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/actions/app_commands.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/format/search_text.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/session.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../hr_api.dart';
import '../hr_routes.dart';

typedef _EventsKey = ({String org, String from, String to, String? employee});

/// The period's events; a document change reloads them.
final _eventsProvider = FutureProvider.autoDispose
    .family<List<HrEvent>, _EventsKey>((ref, key) {
      reloadOnChanges(ref, (c) => c.isDocument);
      return ref
          .watch(hrApiProvider)
          .events(
            org: key.org,
            from: key.from,
            to: key.to,
            employee: key.employee,
          );
    });

/// Events of [events] of the chosen document types and matching [search]
/// (employee, number, summary).
List<HrEvent> filterHrEvents(
  List<HrEvent> events, {
  Set<String> types = const {},
  String search = '',
}) {
  final q = searchFold(search.trim());
  return [
    for (final e in events)
      if ((types.isEmpty || types.contains(e.docType)) &&
          (q.isEmpty ||
              searchFold(e.employeeName).contains(q) ||
              searchFold(e.number).contains(q) ||
              searchFold(e.summary).contains(q)))
        e,
  ];
}

/// «Кадровий журнал»: every HR order and absence of the period in one list
/// (`hr.event.list`), ordered by effective date, with a filter by document kind
/// and a jump to the document.
///
/// Keys: typing searches; ↑↓ move in the list; Enter opens the document;
/// Ctrl+Shift+F5: оновити.
class HrJournalPage extends ConsumerStatefulWidget {
  const HrJournalPage({super.key, this.employee});

  /// Only the events of this employee.
  final String? employee;

  @override
  ConsumerState<HrJournalPage> createState() => _HrJournalPageState();
}

class _HrJournalPageState extends ConsumerState<HrJournalPage> {
  String? _from;
  String? _to;
  final _types = <String>{};
  final _search = TextEditingController();
  final _tableFocus = FocusNode(debugLabel: 'hr-journal');

  @override
  void dispose() {
    _search.dispose();
    _tableFocus.dispose();
    super.dispose();
  }

  void _refresh() => ref.invalidate(_eventsProvider);

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrgIdProvider);
    final Period period = ref.watch(workingPeriodProvider);
    final from = _from ?? '${period.year}-01-01';
    final to = _to ?? period.toIso;
    final types = ref.watch(documentTypesProvider).value ?? const [];
    String typeLabel(String code) =>
        types.where((t) => t.code == code).firstOrNull?.label ?? code;
    if (org == null) {
      return const PageFrame(
        title: 'Кадровий журнал',
        child: EmptyState(message: 'Оберіть організацію'),
      );
    }
    final key = (org: org, from: from, to: to, employee: widget.employee);
    final value = ref.watch(_eventsProvider(key));
    final all = value.value ?? const <HrEvent>[];
    final present = {for (final e in all) e.docType}.toList()
      ..sort((a, b) => compareUk(typeLabel(a), typeLabel(b)));
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(
          LogicalKeyboardKey.f5,
          control: true,
          shift: true,
        ): _refresh,
      },
      child: PageFrame(
        title: 'Кадровий журнал',
        subtitle:
            '${Fmt.date(from)} – ${Fmt.date(to)}'
            '${widget.employee == null ? '' : ' • один працівник'}',
        busy: value.isLoading,
        toolbar: Wrap(
          spacing: DsSpace.md,
          runSpacing: DsSpace.sm,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            SizedBox(
              width: 150,
              child: FieldEditor(
                key: const ValueKey('hr-journal-from'),
                meta: const FieldMeta(
                  name: 'from',
                  label: 'З',
                  kind: FieldKind.date,
                ),
                value: from,
                onChanged: (v, _, {required commit}) {
                  if (v != null && commit) setState(() => _from = '$v');
                },
              ),
            ),
            SizedBox(
              width: 150,
              child: FieldEditor(
                key: const ValueKey('hr-journal-to'),
                meta: const FieldMeta(
                  name: 'to',
                  label: 'По',
                  kind: FieldKind.date,
                ),
                value: to,
                onChanged: (v, _, {required commit}) {
                  if (v != null && commit) setState(() => _to = '$v');
                },
              ),
            ),
            SizedBox(
              width: 260,
              child: DsSearchField(
                key: const Key('hr-journal-search'),
                list: _tableFocus,
                controller: _search,
                hint: 'Працівник, номер, зміст',
                onChanged: (_) => setState(() {}),
              ),
            ),
            for (final t in present)
              FilterChip(
                key: ValueKey('hr-journal-type-$t'),
                label: Text(typeLabel(t)),
                selected: _types.contains(t),
                onSelected: (on) => setState(() {
                  if (on) {
                    _types.add(t);
                  } else {
                    _types.remove(t);
                  }
                }),
              ),
          ],
        ),
        actions: [
          if (widget.employee != null)
            OutlinedButton(
              onPressed: () => context.go(HrRoutes.journal()),
              child: const Text('Усі працівники'),
            ),
          ToolbarIconButton(
            key: const Key('hr-journal-refresh'),
            tooltip: AppCommands.withKey(
              context,
              'Оновити',
              AppCommands.refresh,
            ),
            icon: DsIcons.refresh,
            onPressed: _refresh,
          ),
        ],
        child: AsyncView<List<HrEvent>>(
          value: value,
          onRetry: _refresh,
          data: (events) {
            final rows = filterHrEvents(
              events,
              types: _types,
              search: _search.text,
            );
            return Padding(
              padding: DsPage.body,
              child: Card(
                clipBehavior: Clip.antiAlias,
                child: DenseTable<HrEvent>(
                  key: const Key('hr-journal-table'),
                  focusNode: _tableFocus,
                  autofocus: true,
                  rows: rows,
                  sortPrefsId: 'hr.journal',
                  emptyText: 'Кадрових наказів за період немає',
                  onActivate: (_, e) =>
                      unawaited(context.push(AppRoutes.document(e.doc))),
                  onKey: (event, _) {
                    final ch = event.character;
                    if (event is KeyDownEvent &&
                        ch != null &&
                        ch.trim().isNotEmpty &&
                        !HardwareKeyboard.instance.isControlPressed &&
                        !AppCommands.primaryHeld) {
                      _search.text = '${_search.text}$ch';
                      setState(() {});
                      return KeyEventResult.handled;
                    }
                    if (event is KeyDownEvent &&
                        event.logicalKey == LogicalKeyboardKey.escape &&
                        _search.text.isNotEmpty) {
                      _search.clear();
                      setState(() {});
                      return KeyEventResult.handled;
                    }
                    return KeyEventResult.ignored;
                  },
                  columns: [
                    GridColumn(
                      id: 'effectiveDate',
                      role: ColumnRole.code,
                      label: 'Діє з',
                      value: (e) => Fmt.date(e.effectiveDate),
                    ),
                    GridColumn(
                      id: 'date',
                      role: ColumnRole.date,
                      label: 'Дата',
                      value: (e) => Fmt.date(e.date),
                    ),
                    GridColumn(
                      id: 'number',
                      role: ColumnRole.code,
                      label: 'Номер',
                      value: (e) => e.number,
                    ),
                    GridColumn(
                      id: 'docType',
                      label: 'Документ',
                      value: (e) => typeLabel(e.docType),
                      flex: 2,
                    ),
                    GridColumn(
                      id: 'employeeName',
                      label: 'Працівник',
                      value: (e) => e.employeeName,
                      flex: 3,
                    ),
                    GridColumn(
                      id: 'eventLabel',
                      role: ColumnRole.code,
                      label: 'Подія',
                      value: (e) => e.eventLabel,
                    ),
                    GridColumn(
                      id: 'summary',
                      label: 'Зміст',
                      value: (e) => e.summary,
                      flex: 5,
                      tooltip: (e) => e.summary.replaceAll('; ', '\n'),
                    ),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}
