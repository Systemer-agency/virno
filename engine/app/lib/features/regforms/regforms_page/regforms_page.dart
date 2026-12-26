import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/pickers/pickers.dart';
import '../../../core/ui_prefs.dart';
import '../../../shell/routes.dart';
import '../regforms_api.dart';
import '../regforms_filing.dart';
import '../regforms_filing_strip/regforms_filing_strip.dart';
import '../regforms_models.dart';
import '../regforms_output.dart';
import 'regforms_package_panel.dart';

/// Journal of submissions of an organization for a year (all files).
final regSubmissionsProvider = FutureProvider.autoDispose
    .family<List<RegSubmission>, (String, int)>((ref, key) async {
      try {
        return await ref
            .watch(regformsApiProvider)
            .submissions(org: key.$1, year: key.$2);
      } on RpcException catch (e) {
        if (e.code == RpcErrorCode.methodNotFound) return const [];
        rethrow;
      }
    });

/// «Регламентована звітність»: the «форма × період» grid with statuses from the
/// journal of submissions, a package panel to build, check, export (XML or ZIP)
/// and print a form, the journal itself, and a check of any DPS file.
class RegformsPage extends ConsumerStatefulWidget {
  const RegformsPage({
    super.key,
    this.initialForm,
    this.initialPeriod,
    this.initialDocId,
    this.initialState,
    this.module,
    this.year,
    this.showJournal = false,
  });

  final String? initialForm;
  final String? initialPeriod;

  /// The state the package of the address opens in («звітний новий» from
  /// the warning of the VAT return), when the form has it.
  final RegformDocState? initialState;

  /// The document to open for a per-document form (a tax invoice).
  final String? initialDocId;

  /// Shows only the forms of one module (`vat` from the «ПДВ» section).
  final String? module;
  final int? year;
  final bool showJournal;

  @override
  ConsumerState<RegformsPage> createState() => _RegformsPageState();
}

class _RegformsPageState extends ConsumerState<RegformsPage> {
  /// The year chosen on screen; until then, the year from the address or the
  /// working period (which may still be loading at first).
  int? _chosenYear;
  int get _year =>
      _chosenYear ??
      widget.year ??
      RegPeriod.tryParse(widget.initialPeriod)?.year ??
      ref.read(workingPeriodProvider).year;

  /// Re-reads the year's journal after a report was filed or marked. The panel
  /// and the journal call it after the server answers, by which time this page
  /// may be gone; its journal is `autoDispose`, so then nobody reads it.
  void _refreshJournal(String org) {
    if (!mounted) return;
    // The cells show the filing state that the server judges from the journal,
    // so the year's list of forms is re-read too.
    ref
      ..invalidate(regSubmissionsProvider((org, _year)))
      ..invalidate(regFormsOfYearProvider((org, _year, widget.module)));
  }

  String? _module;
  late bool _journal = widget.showJournal;
  ({RegForm form, RegPeriod period, String? docId, String? docLabel})? _open;
  bool _restored = false;

  /// What the accountant set in the open package. The page keeps it, because
  /// the journal takes the place of the package; another package starts anew.
  /// For the package of the address it begins with [RegformsPage.initialState].
  RegPackageChoice _choice = RegPackageChoice();

  /// Keeps the open package (its state, parameters, tab and what is typed) when
  /// the window crosses the width at which the grid is shown beside it.
  final _packageKey = GlobalKey();

  @override
  void initState() {
    super.initState();
    _module = widget.module;
  }

  /// Opens the package of the form and period given in the address.
  void _restore(List<RegForm> forms) {
    if (_restored) return;
    _restored = true;
    final form = forms.where((f) => f.code == widget.initialForm).firstOrNull;
    final period = RegPeriod.tryParse(widget.initialPeriod);
    if (form == null || period == null) return;
    if (form.perDocument == null) {
      _open = (form: form, period: period, docId: null, docLabel: null);
    } else if (widget.initialDocId case final doc?) {
      _open = (form: form, period: period, docId: doc, docLabel: null);
    }
    if (_open != null) _choice = RegPackageChoice(state: widget.initialState);
  }

  /// Shows the package of [form] for [period]; the one already open keeps what
  /// the accountant set in it.
  void _select(RegForm form, RegPeriod period, {String? docId, String? doc}) {
    final open = _open;
    final same =
        open != null &&
        open.form.code == form.code &&
        open.period.wire == period.wire &&
        open.docId == docId;
    setState(() {
      _journal = false;
      if (!same) _choice = RegPackageChoice();
      _open = (form: form, period: period, docId: docId, docLabel: doc);
    });
  }

  Future<void> _pickDocument(String org, RegForm form) async {
    final picked = await showPageBoundDialog<DocListItem>(
      context,
      builder: (_) => _DocumentPickerDialog(org: org, form: form, year: _year),
    );
    if (picked == null || !mounted) return;
    final date = DateTime.tryParse(picked.date);
    final period = date == null
        ? RegPeriod.month(_year, 1)
        : RegPeriod.month(date.year, date.month);
    _select(
      form,
      period,
      docId: picked.id,
      doc:
          '${picked.typeLabel} № ${picked.number} від ${Fmt.date(picked.date)}',
    );
  }

  /// «Перевірити файл…»: a file of any program, by the embedded XSD.
  Future<String?> _checkFile() async {
    final file = await ref.read(regOutputProvider).pick();
    if (file == null || !mounted) return null;
    final result = await ref
        .read(regformsApiProvider)
        .validate(base64: base64Encode(file.bytes), fileName: file.name);
    if (!mounted) return null;
    await showAppDialog<void>(
      context,
      builder: (_) => RegValidationDialog(fileName: file.name, result: result),
    );
    return null;
  }

  void _refresh(String org) {
    ref
      ..invalidate(regFormsProvider)
      ..invalidate(regFormsOfYearProvider((org, _year, widget.module)))
      ..invalidate(regSubmissionsProvider((org, _year)));
  }

  @override
  Widget build(BuildContext context) {
    // The default year follows the working period.
    ref.watch(workingPeriodProvider);
    final orgAsync = ref.watch(activeOrganizationProvider);
    final org = orgAsync.value;
    final orgId = org?.id;
    // Requested with the organization's tax status in the year's periods,
    // because whether a form applies depends on the status in its reporting
    // period.
    final formsAsync = orgId == null
        ? ref.watch(regFormsProvider)
        : ref.watch(regFormsOfYearProvider((orgId, _year, widget.module)));
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () {
          if (_open != null) setState(() => _open = null);
        },
      },
      child: ActionHost(
        actions: [
          AppAction(
            id: 'checkFile',
            label: 'Перевірити файл…',
            icon: DsIcons.checks,
            run: _checkFile,
          ),
          AppAction(
            id: 'refresh',
            label: 'Оновити',
            icon: DsIcons.refresh,
            shortcut: AppCommands.refresh,
            enabled: orgId != null,
            run: () async {
              if (orgId != null) _refresh(orgId);
              return null;
            },
          ),
        ],
        child: Focus(
          autofocus: true,
          child: PageFrame(
            title: 'Регламентована звітність',
            subtitle: [
              if (org != null) org.name,
              '$_year рік',
              if (_module != null)
                regAreaLabel(_module!, formsAsync.value ?? const []),
            ].join(' • '),
            actions: [
              _YearSwitcher(
                year: _year,
                onChanged: (y) => setState(() {
                  _chosenYear = y;
                  _open = null;
                }),
              ),
              AppSegmented<bool>(
                key: const Key('regforms-view'),
                // `tab:regforms-view-forms`, `tab:regforms-view-journal`
                segments: const [
                  AppSegment(
                    false,
                    'Форми',
                    key: Key('regforms-view-forms'),
                    icon: DsIcons.tiles,
                  ),
                  AppSegment(
                    true,
                    'Журнал подань',
                    key: Key('regforms-view-journal'),
                    icon: DsIcons.history,
                  ),
                ],
                selected: _journal,
                onChanged: (v) => setState(() => _journal = v),
              ),
              const ActionButtons(only: ['checkFile']),
              // The «⋮» menu holds actions that have no separate button (none
              // at present).
              const ActionMoreButton(),
              ToolbarIconButton(
                tooltip: AppCommands.withKey(
                  context,
                  'Можливості',
                  const SingleActivator(LogicalKeyboardKey.f1),
                ),
                icon: DsIcons.help,
                onPressed: () => context.go(
                  AppRoutes.help('regforms', section: 'reporting'),
                ),
              ),
              // The host's «Оновити» button (Ctrl+Shift+F5).
              ActionTarget(
                ids: const {'refresh'},
                child: ToolbarIconButton(
                  tooltip: AppCommands.withKey(
                    context,
                    'Оновити',
                    AppCommands.refresh,
                  ),
                  icon: DsIcons.refresh,
                  onPressed: orgId == null ? null : () => _refresh(orgId),
                ),
              ),
            ],
            child: AsyncView(
              value: orgAsync,
              onRetry: () => ref.invalidate(organizationsProvider),
              data: (o) {
                final id = o?.id;
                if (id == null) {
                  return const EmptyState(
                    icon: DsIcons.companyOff,
                    message:
                        'Немає організацій. Створіть підприємство майстром '
                        '«Нова організація» або в довідниках.',
                  );
                }
                return AsyncView(
                  value: formsAsync,
                  onRetry: () => ref
                    ..invalidate(regFormsProvider)
                    ..invalidate(
                      regFormsOfYearProvider((id, _year, widget.module)),
                    ),
                  data: (forms) {
                    _restore(forms);
                    return _body(context, o!, forms);
                  },
                );
              },
            ),
          ),
        ),
      ),
    );
  }

  Widget _body(BuildContext context, CatalogItem org, List<RegForm> forms) {
    final journalAsync = ref.watch(regSubmissionsProvider((org.id!, _year)));
    if (_journal) {
      return AsyncView(
        value: journalAsync,
        onRetry: () => ref.invalidate(regSubmissionsProvider((org.id!, _year))),
        data: (journal) => RegJournalView(
          org: org.id!,
          journal: journal,
          onChanged: () => _refreshJournal(org.id!),
          onOpen: (s) {
            final form = forms.where((f) => f.code == s.form).firstOrNull;
            final period = s.regPeriod;
            if (form == null || period == null) return;
            _select(
              form,
              period,
              docId: s.docId,
              doc: s.docId == null ? null : s.fileName,
            );
          },
        ),
      );
    }
    if (forms.isEmpty) {
      return const EmptyState(
        icon: DsIcons.doc,
        message:
            'У цій версії сервера ще немає форм регламентованої звітності. '
            'Форми додають модулі (ПДВ, зарплата, податок на прибуток, '
            'фінансова звітність, єдиний податок), коли їх буде '
            'реалізовано. «Перевірити файл…» уже перевіряє будь-який XML ДПС '
            'чи Держстату за офіційними схемами.',
      );
    }
    // Shows only the forms the organization files, as the server decides by its
    // tax status in their reporting periods ([RegForm.visible]); «Показати всі
    // розділи» shows every form for testing.
    final showAll = ref.watch(
      interfacePrefsProvider.select((p) => p.showAllSections),
    );
    final applicable = [
      for (final f in forms)
        if (showAll || f.visible) f,
    ];
    // The tabs are the ones the server places the forms on ([RegForm.area]):
    // the financial statements share the tab of the profit tax (`closing`), as
    // the screen of «Закриття» does.
    final modules = <String>{for (final f in applicable) f.area}.toList()
      ..sort();
    final visible = [
      for (final f in applicable)
        if (_module == null || f.area == _module) f,
    ];
    final grid = _FormsGrid(
      forms: visible,
      year: _year,
      selected: _open,
      onSelect: (f, p) => _select(f, p),
      onPickDocument: (f) => unawaited(_pickDocument(org.id!, f)),
    );
    final filter = modules.length < 2
        ? null
        : AppTabBar.page(
            tabs: [
              const AppTab('Усі', key: Key('regforms-module-all')),
              for (final m in modules)
                AppTab(
                  regAreaLabel(m, applicable),
                  key: Key('regforms-module-$m'),
                ),
            ],
            selected: _module == null ? 0 : modules.indexOf(_module!) + 1,
            onSelected: (i) =>
                setState(() => _module = i == 0 ? null : modules[i - 1]),
          );
    final left = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ?filter,
        Expanded(child: grid),
      ],
    );
    final open = _open;
    if (open == null) return left;
    // Takes the period's filing from the latest list: setting or removing a
    // mark and exporting a file re-read the list ([_refreshJournal]), while the
    // form kept in [_open] comes from the list it was chosen from.
    final filing = open.docId == null
        ? forms
              .where((f) => f.code == open.form.code)
              .firstOrNull
              ?.filingOf(open.period)
        : null;
    final package = RegPackagePanel(
      key: ValueKey(
        '${open.form.code}/${open.period.wire}/${open.docId ?? ''}',
      ),
      org: org,
      form: open.form,
      period: open.period,
      docId: open.docId,
      docLabel: open.docLabel,
      choice: _choice,
      forms: forms,
      onClose: () => setState(() => _open = null),
      onExported: () => _refreshJournal(org.id!),
    );
    // The period's filing state above its package, with the accountant's mark
    // (a mark set in the calendar is shown and can be removed here too).
    final panel = KeyedSubtree(
      key: _packageKey,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (filing != null)
            RegFilingStrip(
              key: ValueKey('filing/${open.form.code}/${open.period.wire}'),
              org: org.id!,
              filing: filing,
              // The package is rebuilt too: its document kind («звітний»,
              // «звітний новий», «уточнюючий») follows the period's filing,
              // and the server refuses to export a package built before the
              // mark changed.
              onChanged: () {
                ref.invalidate(regBuildProvider);
                _refreshJournal(org.id!);
              },
            ),
          Expanded(child: package),
        ],
      ),
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth < 1100) return panel;
        return Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(child: left),
            const VerticalDivider(width: 1),
            SizedBox(width: constraints.maxWidth * 0.55, child: panel),
          ],
        );
      },
    );
  }
}

class _YearSwitcher extends StatelessWidget {
  const _YearSwitcher({required this.year, required this.onChanged});

  final int year;
  final ValueChanged<int> onChanged;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      ToolbarIconButton(
        key: const Key('regforms-year-prev'),
        tooltip: 'Попередній рік',
        icon: DsIcons.chevronLeft,
        onPressed: () => onChanged(year - 1),
      ),
      withSemanticsId(
        'status:regforms-year',
        Text('$year', style: DsText.title(context)),
      ),
      ToolbarIconButton(
        key: const Key('regforms-year-next'),
        tooltip: 'Наступний рік',
        icon: DsIcons.chevronRight,
        onPressed: () => onChanged(year + 1),
      ),
    ],
  );
}

/// The forms of the year as a register: a sheet for every tax or authority, a
/// line for every report, and in the line the year in even cells, so the periods
/// of all the reports stand under one another as in a calendar: a quarter is
/// three months wide. In a narrow place (a phone, the grid beside an open
/// package) the year goes under the name of the report.
class _FormsGrid extends StatelessWidget {
  const _FormsGrid({
    required this.forms,
    required this.year,
    required this.selected,
    required this.onSelect,
    required this.onPickDocument,
  });

  final List<RegForm> forms;
  final int year;
  final ({RegForm form, RegPeriod period, String? docId, String? docLabel})?
  selected;
  final void Function(RegForm form, RegPeriod period) onSelect;
  final ValueChanged<RegForm> onPickDocument;

  /// The width of a register from which the year stands beside the name of the
  /// report, and the share of the line it takes.
  static const double _besideFrom = 960;
  static const double _yearShare = 0.6;

  /// The narrowest cell of a period: «Вер» and «подано» are not cut in it.
  static const double _cell = 54;

  @override
  Widget build(BuildContext context) {
    final byModule = <String, List<RegForm>>{};
    for (final f in forms) {
      byModule.putIfAbsent(f.area, () => []).add(f);
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth - DsPage.gutter * 2;
        return ListView(
          key: const Key('regforms-grid'),
          padding: DsPage.body,
          children: [
            for (final (i, e) in byModule.entries.indexed) ...[
              if (i > 0) const SizedBox(height: DsPage.blockGap),
              TitledCard(
                title: regAreaLabel(e.key, e.value),
                padding: EdgeInsets.zero,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final (j, r) in regReports(e.value).indexed) ...[
                      if (j > 0)
                        const Divider(
                          height: DsLine.rule,
                          thickness: DsLine.rule,
                        ),
                      _formRow(context, r, width),
                    ],
                  ],
                ),
              ),
            ],
          ],
        );
      },
    );
  }

  /// One line per report: editions of the form (J0500110 → J0500111)
  /// share it, and each period cell opens the edition valid for it.
  Widget _formRow(BuildContext context, RegReport report, double width) {
    final theme = Theme.of(context);
    final small = theme.textTheme.bodySmall;
    final periods = report.periodsOf(year);
    final editions = report.editionsOf(year);
    // The title and the norm of the newest edition of the year.
    final f = editions.last;
    final beside = width >= _besideFrom && f.perDocument == null;
    final about = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(f.title, style: SectionTitle.styleOf(context, minor: true)),
        Text(editions.map((e) => e.code).join(' · '), style: small?.tabular),
        if (editions.length > 1)
          Text(
            'Редакції: ${editions.map(regEditionLabel).join('; ')}',
            style: small,
          ),
        // The norm and the deadline of a report take two lines each; the rest is
        // under the pointer, so the year of every report is in sight.
        if (f.norm.isNotEmpty) _TwoLines(f.norm, style: small),
        // With «Показати всі розділи», a form the organization does not
        // file shows why ([RegForm.hiddenReason]).
        if (!f.visible && f.hiddenReason != null)
          Text(
            'Не для цієї організації: ${f.hiddenReason}',
            key: Key('regforms-hidden-${f.code}'),
            style: small,
          ),
        if (f.deadlineText case final t?)
          _TwoLines(
            'Строк подання: $t',
            key: Key('regforms-deadline-${f.code}'),
            style: small,
          ),
        if (f.annexes.isNotEmpty || f.linked.isNotEmpty)
          Text(
            [
              if (f.annexes.isNotEmpty)
                'Додатки: ${f.annexes.map((a) => a.code).join(', ')}',
              if (f.linked.isNotEmpty)
                'Подається разом з: '
                    '${f.linked.map((a) => a.code).join(', ')}',
            ].join('; '),
            style: small,
          ),
        if (f.perDocument != null) ...[
          const SizedBox(height: DsSpace.md),
          keyedAction(
            OutlinedButton.icon(
              key: Key('regforms-pick-${f.code}'),
              onPressed: () => onPickDocument(f),
              icon: const Icon(DsIcons.doc),
              label: const Text('Сформувати з документа…'),
            ),
          ),
        ] else if (periods.isEmpty)
          Text('Форма не діє в $year році', style: small),
      ],
    );
    final room = beside ? width * _yearShare : width;
    // The columns part the periods evenly, so the last row of cells is full.
    final fit = CellGrid.fitting(room, _cell);
    final columns = [
      periods.length,
      if (periods.length > 4) ...[6, 4, 3],
    ].firstWhere((c) => c <= fit, orElse: () => 2);
    final cells = periods.isEmpty || f.perDocument != null
        ? null
        : CellGrid(
            columns: columns,
            fill: beside,
            children: [
              // `action:regforms-cell-<form>-<period>`: pressing the cell
              // opens the period's package; the cell announces the period
              // and the status of its submission.
              for (final (p, edition) in periods)
                withSemanticsId(
                  'action:regforms-cell-${edition.code}-${p.wire}',
                  _PeriodCell(
                    key: Key('regforms-cell-${edition.code}-${p.wire}'),
                    period: p,
                    filing: edition.filingOf(p),
                    wide: CellGrid.cellWidth(room, columns) >= _wideCell,
                    selected:
                        selected?.form.code == edition.code &&
                        selected?.period == p,
                    onTap: () => onSelect(edition, p),
                  ),
                ),
            ],
          );
    final Widget line = Padding(padding: TitledCard.bodyPadding, child: about);
    // `item:form:<report>`: the line of a report announces its codes, title, norm
    // and deadline.
    return KeyedSubtree(
      key: Key('regforms-form-${report.key}'),
      child: withSemanticsId(
        'item:form:${report.key}',
        cells == null
            ? line
            : beside
            ? IntrinsicHeight(
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Expanded(child: line),
                    const VerticalDivider(
                      width: DsLine.rule,
                      thickness: DsLine.rule,
                    ),
                    SizedBox(width: room, child: cells),
                  ],
                ),
              )
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  line,
                  const Divider(height: DsLine.rule, thickness: DsLine.rule),
                  cells,
                ],
              ),
      ),
    );
  }

  /// The cell of a quarter: the mark and the word side by side.
  static const double _wideCell = 110;
}

/// A text of up to two lines, whole under the pointer. A line of the register
/// measures its height, so `OverflowText`, which measures the text itself, does
/// not fit here.
class _TwoLines extends StatelessWidget {
  const _TwoLines(this.text, {super.key, this.style});

  final String text;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: text,
    excludeFromSemantics: true,
    child: Text(
      text,
      maxLines: 2,
      overflow: TextOverflow.ellipsis,
      style: style,
    ),
  );
}

/// A period of a report: its name and the state of the report in it. A report
/// that was filed has the check mark, any other its state in words.
class _PeriodCell extends StatelessWidget {
  const _PeriodCell({
    super.key,
    required this.period,
    required this.filing,
    required this.wide,
    required this.selected,
    required this.onTap,
  });

  final RegPeriod period;

  /// The filing state the server judged from the journal of submissions; `null`
  /// if the list was read without the organization.
  final RegFilingState? filing;

  /// Whether the word stands beside the mark; in the narrow cell of a month it is
  /// under it.
  final bool wide;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final f = filing;
    final tone = f?.kind.tone ?? StatusTone.neutral;
    final filed = f?.isFiled ?? false;
    final tooltip = f == null
        ? period.label
        : [
            '${period.label}: ${f.label}',
            if (f.kind == RegformFilingKind.beforeStart)
              'звіт за цей період складали до програми',
            if (f.filedOn case final d?) 'від ${Fmt.date(d)}',
            if (f.receipt case final r? when r.isNotEmpty) 'квитанція № $r',
            if (f.filedBy case final o?) o.text,
          ].join(', ');
    final word = Text(
      f?.label ?? '',
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      textAlign: TextAlign.center,
      style: DsText.caption(context).copyWith(
        fontSize: DsFontSize.small,
        color: tone == StatusTone.neutral
            ? scheme.onSurfaceVariant
            : scheme.toneColor(tone),
      ),
    );
    return Tooltip(
      message: tooltip,
      child: Material(
        type: MaterialType.transparency,
        child: InkCell(
          onTap: onTap,
          child: DecoratedBox(
            // The period whose package is open: a line of ink at the foot of its
            // cell, as the month at work in the year of «Закриття».
            decoration: BoxDecoration(
              border: selected
                  ? Border(
                      bottom: BorderSide(
                        color: scheme.onSurface,
                        width: DsLine.focus,
                      ),
                    )
                  : null,
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                vertical: DsSpace.md,
                horizontal: DsSpace.xxs,
              ),
              child: Column(
                children: [
                  Text(
                    period.shortLabel,
                    style: DsText.strong(context).copyWith(
                      color: filed || selected ? null : scheme.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(height: DsSpace.xs),
                  if (!filed)
                    word
                  else if (wide)
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        const CheckMark(),
                        const SizedBox(width: DsSpace.xs),
                        Flexible(child: word),
                      ],
                    )
                  else ...[
                    const CheckMark(),
                    word,
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Picks the document a per-document form (a tax invoice) is made for: the
/// standard picker ([PickerScaffold]) over the posted documents of the
/// form's type in [year].
class _DocumentPickerDialog extends ConsumerWidget {
  const _DocumentPickerDialog({
    required this.org,
    required this.form,
    required this.year,
  });

  final String org;
  final RegForm form;
  final int year;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final api = ref.watch(apiProvider);
    return PickerScaffold<DocListItem>(
      key: const Key('regforms-doc-picker'),
      title: '${form.code}: виберіть документ',
      initialSearch: '',
      searchHint: 'Номер, контрагент або коментар',
      emptyFiltered: 'проведених документів за $year рік',
      sortPrefsId: 'picker.regforms.${form.perDocument}',
      rowKey: (d) => d.id,
      load: (q) async {
        final page = await api.docList(
          org: org,
          types: [form.perDocument!],
          from: '$year-01-01',
          to: '$year-12-31',
          status: DocStatus.posted,
          search: q.search,
          limit: 500,
        );
        return ChoicePaged(items: page.items, total: page.total);
      },
      columns: [
        GridColumn(
          id: 'date',
          role: ColumnRole.date,
          label: 'Дата',
          value: (d) => Fmt.date(d.date),
        ),
        GridColumn(
          id: 'number',
          role: ColumnRole.code,
          label: 'Номер',
          value: (d) => d.number,
        ),
        GridColumn(
          id: 'counterparty',
          label: 'Контрагент',
          value: (d) => d.counterparty ?? '',
          flex: 3,
        ),
        GridColumn(
          id: 'currency',
          role: ColumnRole.amount,
          label: 'Сума',
          value: (d) => Fmt.amountIn(d.total, d.currency),
        ),
      ],
    );
  }
}

/// Result of «Перевірити файл…».
class RegValidationDialog extends StatelessWidget {
  const RegValidationDialog({
    super.key,
    required this.fileName,
    required this.result,
  });

  final String fileName;
  final RegValidation result;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final problems = result.all;
    return AppDialog(
      key: const Key('regforms-validation'),
      title: result.valid
          ? 'Файл відповідає схемі ${regRecipientOf(result.form)}'
          : 'Файл має помилки',
      dismiss: DialogDismiss.close,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('Файл: $fileName'),
          if (result.form != null)
            Text(
              'Форма: ${result.form}'
              '${result.title == null ? '' : ' — ${result.title}'}',
            ),
          const SizedBox(height: DsSpace.md),
          if (result.valid && problems.isEmpty)
            Text(
              'Перевірено за вбудованою XSD-схемою ${regRecipientOf(result.form)}, '
              'кодуванням windows-1251 і відповідністю імені файлу заголовку. '
              'Остаточний протокол перевірки видає ${regRecipient(result.form)} '
              'після подання.',
            ),
          for (final p in problems)
            Padding(
              padding: const EdgeInsets.only(bottom: DsSpace.xs),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Icon(DsIcons.error, size: 18, color: theme.colorScheme.error),
                  const SizedBox(width: DsSpace.sm),
                  Expanded(
                    child: Builder(
                      builder: (_) {
                        final text = p.field == null || p.field!.isEmpty
                            ? p.message
                            : '${p.field}: ${p.message}';
                        // The label: a selectable text without one is empty in
                        // the browser's tree.
                        return SelectableText(text, semanticsLabel: text);
                      },
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

/// A year's journal of submissions: every exported file with its state, numbers
/// and DPS status. Files can be downloaded again byte for byte, and packages
/// can be marked accepted or rejected (квитанції ДПС вносяться вручну).
class RegJournalView extends ConsumerStatefulWidget {
  const RegJournalView({
    super.key,
    required this.org,
    required this.journal,
    required this.onChanged,
    required this.onOpen,
  });

  final String org;
  final List<RegSubmission> journal;
  final VoidCallback onChanged;
  final ValueChanged<RegSubmission> onOpen;

  @override
  ConsumerState<RegJournalView> createState() => _RegJournalViewState();
}

class _RegJournalViewState extends ConsumerState<RegJournalView> {
  /// The file is saved even if the journal has gone while it came.
  Future<String?> _download(RegSubmission s) async {
    final output = ref.read(regOutputProvider);
    final d = await ref.read(regformsApiProvider).download(s.id);
    return output.save(d.fileName, decodeDownload(d), d.contentType);
  }

  Future<String?> _status(RegSubmission s, RegformStatus status) async {
    final done = await showRegStatusDialog(context, s, status);
    if (done == null) return null;
    widget.onChanged();
    return 'Позначено: '
        '${regAcceptedLabel(s.form, accepted: status == RegformStatus.accepted)}';
  }

  /// The actions for every file in the journal; each row has their buttons.
  List<AppAction> get _actions => [
    for (final s in widget.journal) ...[
      AppAction(
        id: 'download-${s.id}',
        label: 'Завантажити файл знову',
        run: () => _download(s),
      ),
      if (s.isMain)
        for (final status in const [
          RegformStatus.accepted,
          RegformStatus.rejected,
        ])
          AppAction(
            id: '${status.wire}-${s.id}',
            label:
                '${_cap(regAcceptedLabel(s.form, accepted: status == RegformStatus.accepted))}…',
            run: () => _status(s, status),
          ),
    ],
  ];

  @override
  Widget build(BuildContext context) {
    if (widget.journal.isEmpty) {
      return const EmptyState(
        icon: DsIcons.history,
        message:
            'За цей рік ще нічого не вивантажено. Файл потрапляє в журнал, '
            'коли його завантажено кнопкою «Завантажити XML».',
      );
    }
    return ActionHost(
      actions: _actions,
      child: Builder(builder: _list),
    );
  }

  Widget _list(BuildContext context) {
    final host = ActionHost.of(context);
    // `grid:regforms.journal`; the submission at position `i` is
    // `grid:regforms.journal/<i>`.
    return withSemanticsId(
      'grid:regforms.journal',
      ListView.separated(
        key: const Key('regforms-journal'),
        padding: const EdgeInsets.all(16),
        itemCount: widget.journal.length,
        separatorBuilder: (_, _) => const Divider(height: 1),
        itemBuilder: (context, i) => withSemanticsId(
          'grid:regforms.journal/$i',
          _submission(context, host, widget.journal[i]),
        ),
      ),
    );
  }

  Widget _submission(
    BuildContext context,
    ActionHostState host,
    RegSubmission s,
  ) {
    final tone = s.status.tone;
    return ListTile(
      key: Key('regforms-journal-${s.id}'),
      dense: true,
      leading: Icon(s.isMain ? DsIcons.doc : DsIcons.attach),
      title: Text(
        '${s.form} ${s.title} — ${s.periodLabel}',
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
      ),
      subtitle: Text(
        [
          s.state.label + (s.cDocType > 0 ? ' № ${s.cDocType}' : ''),
          s.fileName,
          if (s.createdAt != null) Fmt.dateTime(s.createdAt),
          if (s.deadline != null) 'строк — до ${Fmt.date(s.deadline)}',
          if (s.statusNote != null) s.statusNote!,
        ].join(' • '),
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
      ),
      onTap: () => widget.onOpen(s),
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          StatusPill(tone: tone, label: s.statusLabel),
          ToolbarIconButton(
            key: Key('regforms-journal-download-${s.id}'),
            tooltip: 'Завантажити файл знову',
            icon: DsIcons.download,
            onPressed: host.busy
                ? null
                : () => unawaited(host.run('download-${s.id}')),
          ),
          if (s.isMain)
            withSemanticsId(
              'action:regforms-journal-status-${s.id}',
              PopupMenuButton<RegformStatus>(
                key: Key('regforms-journal-status-${s.id}'),
                tooltip: 'Квитанція ${regRecipientOf(s.form)}',
                enabled: !host.busy,
                onSelected: (v) => unawaited(host.run('${v.wire}-${s.id}')),
                // The keyboard walks the menu opened by a click too.
                itemBuilder: (_) => [
                  ArrowMenu(
                    entries: [
                      PopupMenuItem(
                        value: RegformStatus.accepted,
                        child: withSemanticsId(
                          'action:regforms-journal-accepted',
                          Text(
                            '${_cap(regAcceptedLabel(s.form, accepted: true))}…',
                          ),
                        ),
                      ),
                      PopupMenuItem(
                        value: RegformStatus.rejected,
                        child: withSemanticsId(
                          'action:regforms-journal-rejected',
                          Text(
                            '${_cap(regAcceptedLabel(s.form, accepted: false))}…',
                          ),
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

/// Asks for the DPS receipt note and records the status of [s]
/// (`regforms.submission.setStatus`). Returns the recorded status, or `null` if
/// cancelled.
Future<RegformStatus?> showRegStatusDialog(
  BuildContext context,
  RegSubmission s,
  RegformStatus status,
) {
  final accepted = status == RegformStatus.accepted;
  return showAppDialog<RegformStatus>(
    context,
    builder: (_) => Consumer(
      builder: (context, ref, _) => FormDialog<RegformStatus>(
        id: 'regforms-status',
        title: _cap(regAcceptedLabel(s.form, accepted: accepted)),
        saveLabel: 'Позначити',
        message:
            '${s.form} ${s.periodLabel}, ${s.fileName}\n\n'
            '${accepted ? 'Позначте, коли отримано квитанцію № 2 про прийняття.' : '${regIsStat(s.form) ? 'Звіт, який Держстат не прийняв' : 'Документ, який ДПС не прийняла'}, вважається неподаним: його можна сформувати й вивантажити знову з тими самими номерами.'}',
        initial: {if (accepted) 'filedOn': ref.read(businessTodayProvider)},
        fields: [
          // A «прийнято» receipt files the report: its day and number are facts
          // of the journal of submissions.
          if (accepted) ...const [
            FieldMeta(
              name: 'filedOn',
              label: 'Дата подання',
              kind: FieldKind.date,
              required: true,
            ),
            FieldMeta(
              name: 'receipt',
              label: 'Реєстраційний номер квитанції',
              kind: FieldKind.string,
            ),
          ],
          FieldMeta(
            name: 'note',
            label: accepted ? 'Примітка' : 'Примітка (причина)',
            kind: FieldKind.string,
          ),
        ],
        save: (values) async {
          await ref
              .read(regformsApiProvider)
              .setStatus(
                s.packageId,
                status,
                note: values['note'] as String?,
                filedOn: values['filedOn'] as String?,
                receipt: values['receipt'] as String?,
              );
          return status;
        },
      ),
    ),
  );
}

/// The text with a capital first letter: «Прийнято ДПС».
String _cap(String s) => s.isEmpty ? s : s[0].toUpperCase() + s.substring(1);
