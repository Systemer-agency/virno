import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/api/job_runner.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/ui/ds/ds.dart';
import '../closing_api.dart';
import '../closing_impact.dart';
import '../diagnostic_view.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/job_progress/job_progress.dart';

/// Title of the re-closing impact report.
const impactTitle = 'Що зміниться після перезакриття';

/// «Дт 243 482,00» / «Кт 41 000,00» / «0,00» for a balance debit − credit.
String impactBalance(String balance) {
  final v = double.tryParse(balance) ?? 0;
  if (v == 0) return Fmt.amount('0');
  final abs = balance.startsWith('-') ? balance.substring(1) : balance;
  return '${v > 0 ? 'Дт' : 'Кт'} ${Fmt.amount(abs)}';
}

/// «+1 000,00» / «−1 000,00» / «—» for a difference.
String impactDelta(String delta) {
  final v = double.tryParse(delta) ?? 0;
  if (v == 0) return '—';
  final abs = delta.startsWith('-') ? delta.substring(1) : delta;
  return '${v > 0 ? '+' : '−'}${Fmt.amount(abs)}';
}

/// «Дт +1 000,00» / «Кт +29,10» / «—» for the change in a debit − credit
/// balance, shown as a balance with its side, so a credit balance that grew is
/// «Кт +», not a bare «−».
String impactBalanceDelta(String delta) {
  final v = double.tryParse(delta) ?? 0;
  if (v == 0) return '—';
  final abs = delta.startsWith('-') ? delta.substring(1) : delta;
  return '${v > 0 ? 'Дт' : 'Кт'} +${Fmt.amount(abs)}';
}

/// What differs after a repost, worded for the accountant: `primary` is the
/// document's own entries and movements; another source is what a calculator or
/// a closing step derives from it.
String repostSource(String source) => switch (source) {
  'primary' => 'проводки й рухи документа',
  _ => 'розрахунок «$source»',
};

/// The impact of re-closing one month (`closing.impact.start`): the changed
/// lines of the trial balance (balance before, after and the difference, and
/// the turnovers that change), the closing entries of every step that change,
/// the changed lines of the VAT return and the later closed months that change
/// too, or that nothing changes. A month whose re-closing would fail shows the
/// error and its diagnostics.
///
/// The view scrolls by itself and takes keyboard focus: it is one Tab stop, and
/// ↑ ↓ PgUp PgDn Home End scroll it. In the semantics tree it is
/// `section:closing-impact`, with tables `grid:closing.impact.tb`,
/// `grid:closing.impact.steps` and `grid:closing.impact.vat`.
///
/// With [onRepostCheck] the view also lists, on demand, the documents of the
/// month that would give different entries after a repost because the program's
/// rules changed since they were posted (`integrity.repost.start`, a dry run):
/// «Перевірити документи», then the table `grid:closing.impact.repost` or a
/// note that there are none.
class ClosingImpactView extends StatefulWidget {
  const ClosingImpactView({
    super.key,
    required this.impact,
    this.later = const [],
    this.autofocus = false,
    this.takeFocus = false,
    this.onRepostCheck,
  });

  final MonthImpact impact;

  /// The later closed months that change too.
  final List<Period> later;
  final bool autofocus;

  /// Takes keyboard focus when shown, even if something else holds it (unlike
  /// [autofocus], which yields to a focused node in its scope): used for the
  /// report that replaced the focused «Порахувати» (`ClosingImpactPanel`).
  final bool takeFocus;

  /// Runs the trial repost of the month's documents; `null` means there is no
  /// such section. It is a long operation of the server in parts: the view
  /// passes a control to the call and shows its progress with «Скасувати»
  /// ([JobProgressView]).
  final Future<RepostCheck> Function(JobControl control)? onRepostCheck;

  @override
  State<ClosingImpactView> createState() => _ClosingImpactViewState();
}

class _ClosingImpactViewState extends State<ClosingImpactView> {
  final _scroll = ScrollController();
  final _sideways = ScrollController();
  final _focus = FocusNode(debugLabel: 'closing-impact');

  /// The result of the trial repost, its error and whether it is running.
  RepostCheck? _repost;
  String? _repostError;

  /// The check now running: its progress and «Скасувати».
  JobControl? _repostJob;

  bool get _repostBusy => _repostJob != null;

  Future<void> _runRepost() async {
    final run = widget.onRepostCheck;
    if (run == null || _repostBusy) return;
    final control = JobControl();
    setState(() {
      _repostJob = control;
      _repostError = null;
    });
    try {
      final r = await run(control);
      if (!mounted) return;
      setState(() => _repost = r);
    } on JobStopped catch (e) {
      // A cancellation by the user is not an error to show.
      if (!mounted || e.cancelled) return;
      setState(() => _repostError = describeError(e));
    } on Object catch (e) {
      if (!mounted) return;
      setState(() => _repostError = describeError(e));
    } finally {
      if (mounted) setState(() => _repostJob = null);
      control.dispose();
    }
  }

  @override
  void initState() {
    super.initState();
    _focus.addListener(_onFocus);
    if (widget.takeFocus) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _focus.requestFocus();
      });
    }
  }

  @override
  void dispose() {
    _focus.dispose();
    _scroll.dispose();
    _sideways.dispose();
    super.dispose();
  }

  void _onFocus() => setState(() {});

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    if (!_scroll.hasClients) return KeyEventResult.ignored;
    final p = _scroll.position;
    const step = 48.0;
    final target = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowDown => p.pixels + step,
      LogicalKeyboardKey.arrowUp => p.pixels - step,
      LogicalKeyboardKey.pageDown => p.pixels + p.viewportDimension * 0.9,
      LogicalKeyboardKey.pageUp => p.pixels - p.viewportDimension * 0.9,
      LogicalKeyboardKey.home => p.minScrollExtent,
      LogicalKeyboardKey.end => p.maxScrollExtent,
      _ => null,
    };
    if (target == null) return KeyEventResult.ignored;
    final to = target.clamp(p.minScrollExtent, p.maxScrollExtent);
    if (to == p.pixels) return KeyEventResult.handled;
    _scroll.jumpTo(to);
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return withSemanticsId(
      'section:closing-impact',
      Focus(
        focusNode: _focus,
        autofocus: widget.autofocus,
        onKeyEvent: _onKey,
        child: DecoratedBox(
          position: DecorationPosition.foreground,
          decoration: BoxDecoration(
            border: Border.all(
              color: _focus.hasFocus ? scheme.primary : Colors.transparent,
            ),
          ),
          child: Scrollbar(
            controller: _scroll,
            thumbVisibility: true,
            child: SingleChildScrollView(
              controller: _scroll,
              padding: const EdgeInsets.all(DsSpace.lg),
              child: _content(context),
            ),
          ),
        ),
      ),
    );
  }

  Widget _content(BuildContext context) {
    final m = widget.impact;
    final muted = DsText.captionMuted(context);
    final vat = m.vat;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SectionTitle('$impactTitle: ${m.period.label}'),
        const SizedBox(height: DsSpace.sm),
        withSemanticsId(
          'status:closing-impact-baseline',
          Text(switch (m.baseline) {
            ClosingBaseline.closing =>
              'Порівняння з даними, з якими місяць закрито: видно і зміни '
                  'документів після закриття, і результат перезакриття. '
                  'Розрахунок виконано без збереження.',
            ClosingBaseline.current =>
              'Місяць закрито до того, як програма зберігала дані закриття: '
                  'показано лише вплив перезакриття на поточні дані. '
                  'Розрахунок виконано без збереження.',
          }, style: muted),
        ),
        if (m.reasons.isNotEmpty) ...[
          const SizedBox(height: DsSpace.md),
          withSemanticsId(
            'status:closing-impact-reasons',
            NoticeBanner(
              key: const Key('closing-impact-reasons'),
              tone: StatusTone.warning,
              text: m.reasons.length == 1
                  ? 'Чому потрібне перезакриття: ${m.reasons.first}.'
                  : 'Чому потрібне перезакриття:\n'
                        '${m.reasons.map((r) => '• $r').join('\n')}',
            ),
          ),
        ],
        if (m.failed) ...[
          const SizedBox(height: DsSpace.lg),
          NoticeBanner(
            key: const Key('closing-impact-failed'),
            tone: StatusTone.error,
            text:
                m.error ??
                'Перезакриття місяця не вдасться: усуньте помилки кроків.',
          ),
          const SizedBox(height: DsSpace.md),
          DiagnosticList(
            semanticsId: 'closing.impact.diagnostics',
            diagnostics: m.diagnostics,
            period: m.period,
            shrinkWrap: true,
          ),
        ] else if (m.unchanged) ...[
          const SizedBox(height: DsSpace.lg),
          withSemanticsId(
            'status:closing-impact-unchanged',
            NoticeBanner(
              key: const Key('closing-impact-unchanged'),
              tone: StatusTone.success,
              text:
                  'Перезакриття нічого не змінить: проводки закриття, '
                  'оборотно-сальдова відомість і декларація з ПДВ за '
                  '${m.period.label.toLowerCase()} лишаються такими самими.',
            ),
          ),
        ] else ...[
          const SizedBox(height: DsSpace.xl),
          const SectionTitle.minor('Оборотно-сальдова відомість'),
          const SizedBox(height: DsSpace.sm),
          if (m.trialBalance.isEmpty)
            Text(
              'Без змін',
              key: const Key('closing-impact-tb-none'),
              style: muted,
            )
          else
            _trialBalance(m),
          const SizedBox(height: DsSpace.xl),
          const SectionTitle.minor('Проводки кроків закриття'),
          const SizedBox(height: DsSpace.sm),
          if (m.steps.isEmpty)
            Text(
              'Кроки закриття дадуть той самий результат',
              key: const Key('closing-impact-steps-none'),
              style: muted,
            )
          else
            _steps(m),
          if (vat != null) ...[
            const SizedBox(height: DsSpace.xl),
            const SectionTitle.minor('Декларація з ПДВ'),
            const SizedBox(height: DsSpace.sm),
            if (vat.isEmpty)
              Text(
                'Без змін',
                key: const Key('closing-impact-vat-none'),
                style: muted,
              )
            else ...[
              _vat(vat),
              const SizedBox(height: DsSpace.sm),
              Text(
                'Якщо декларацію вже подано, після перезакриття сформуйте '
                '«Звітний новий» (до граничного строку) або «Уточнюючий» '
                '(п. 50.1 ПКУ).',
                style: muted,
              ),
            ],
          ],
        ],
        if (widget.onRepostCheck != null) ...[
          const SizedBox(height: DsSpace.xl),
          ..._repostSection(context),
        ],
        if (widget.later.isNotEmpty) ...[
          const SizedBox(height: DsSpace.xl),
          withSemanticsId(
            'status:closing-impact-later',
            NoticeBanner(
              key: const Key('closing-impact-later'),
              tone: StatusTone.info,
              text:
                  'Перезакриття зачепить і наступні закриті місяці: '
                  '${periodList(widget.later)}. Їх буде перезакрито по '
                  'черзі.',
            ),
          ),
        ],
      ],
    );
  }

  /// «Документи, що зміняться після перепроведення»: the button of the
  /// trial repost, then its answer.
  List<Widget> _repostSection(BuildContext context) {
    final muted = DsText.captionMuted(context);
    final r = _repost;
    final period = widget.impact.period.label.toLowerCase();
    return [
      const SectionTitle.minor('Документи, що зміняться після перепроведення'),
      const SizedBox(height: DsSpace.sm),
      Text(
        'Документи, проведені до оновлення програми, мають проводки за '
        'тодішніми правилами. Перевірка перепроводить документи за '
        '$period без збереження і називає ті, що дадуть інші проводки чи '
        'рухи. Перепроведіть їх перед перезакриттям.',
        style: muted,
      ),
      const SizedBox(height: DsSpace.sm),
      Align(
        alignment: Alignment.centerLeft,
        child: BusyButton(
          key: const Key('closing-impact-repost-run'),
          busy: _repostBusy,
          onPressed: _runRepost,
          icon: Icons.fact_check_outlined,
          label: const Text('Перевірити документи'),
          kind: DsButtonKind.outlined,
        ),
      ),
      if (_repostJob case final job?) ...[
        const SizedBox(height: DsSpace.sm),
        JobProgressView(
          key: const Key('closing-impact-repost-progress'),
          control: job,
          unit: 'Місяць',
        ),
      ],
      if (_repostError case final e?) ...[
        const SizedBox(height: DsSpace.sm),
        NoticeBanner(
          key: const Key('closing-impact-repost-error'),
          tone: StatusTone.error,
          text: e,
        ),
      ],
      if (r != null) ...[
        const SizedBox(height: DsSpace.sm),
        if (r.differences.isEmpty && r.errors.isEmpty)
          withSemanticsId(
            'status:closing-impact-repost-none',
            NoticeBanner(
              key: const Key('closing-impact-repost-none'),
              tone: StatusTone.success,
              text:
                  'Перепроведення нічого не змінить: перевірено документів — '
                  '${r.reposted}.',
            ),
          )
        else ...[
          if (r.differences.isNotEmpty)
            _wide(
              SimpleTable(
                key: const Key('closing-impact-repost'),
                semanticsId: 'closing.impact.repost',
                columns: const [
                  SimpleColumn('Документ', id: 'document'),
                  SimpleColumn(
                    'Дата',
                    id: 'date',
                    width: IntrinsicColumnWidth(),
                  ),
                  SimpleColumn('Що зміниться', id: 'sources'),
                ],
                rows: [
                  for (final d in r.differences)
                    [
                      SimpleCell(d.title),
                      SimpleCell(Fmt.date(d.date)),
                      SimpleCell(d.sources.map(repostSource).join(', ')),
                    ],
                ],
              ),
              minWidth: 640,
            ),
          if (r.errors.isNotEmpty) ...[
            const SizedBox(height: DsSpace.sm),
            NoticeBanner(
              key: const Key('closing-impact-repost-refused'),
              tone: StatusTone.warning,
              text:
                  'Не перепровелися:\n'
                  '${r.errors.map((e) => '• ${e.message}').join('\n')}',
            ),
          ],
        ],
      ],
    ];
  }

  /// [table] at least [minWidth] wide: a narrow box (a dialog, a small
  /// window) scrolls it sideways instead of squeezing the names into a
  /// column of letters.
  Widget _wide(Widget table, {double minWidth = 760}) => LayoutBuilder(
    builder: (context, constraints) {
      if (constraints.maxWidth >= minWidth) return table;
      return Scrollbar(
        controller: _sideways,
        thumbVisibility: true,
        child: SingleChildScrollView(
          controller: _sideways,
          scrollDirection: Axis.horizontal,
          child: SizedBox(width: minWidth, child: table),
        ),
      );
    },
  );

  Widget _trialBalance(MonthImpact m) {
    String turn(String delta) => impactDelta(delta);
    return _wide(
      SimpleTable(
        key: const Key('closing-impact-tb'),
        semanticsId: 'closing.impact.tb',
        columns: const [
          SimpleColumn('Рахунок', id: 'account', width: IntrinsicColumnWidth()),
          SimpleColumn('Назва', id: 'name'),
          SimpleColumn(
            'Сальдо до',
            id: 'before',
            numeric: true,
            width: IntrinsicColumnWidth(),
          ),
          SimpleColumn(
            'Сальдо після',
            id: 'after',
            numeric: true,
            width: IntrinsicColumnWidth(),
          ),
          SimpleColumn(
            'Різниця',
            id: 'delta',
            numeric: true,
            width: IntrinsicColumnWidth(),
          ),
          SimpleColumn(
            'Оборот Дт, різниця',
            id: 'turnDr',
            numeric: true,
            width: IntrinsicColumnWidth(),
          ),
          SimpleColumn(
            'Оборот Кт, різниця',
            id: 'turnCr',
            numeric: true,
            width: IntrinsicColumnWidth(),
          ),
        ],
        rows: [
          for (final t in m.trialBalance)
            [
              SimpleCell(t.account),
              SimpleCell(t.accountName),
              SimpleCell(impactBalance(t.before.balance)),
              SimpleCell(impactBalance(t.after.balance)),
              SimpleCell(impactBalanceDelta(t.delta.balance)),
              SimpleCell(turn(t.delta.turnDr)),
              SimpleCell(turn(t.delta.turnCr)),
            ],
        ],
      ),
    );
  }

  Widget _steps(MonthImpact m) => _wide(
    SimpleTable(
      key: const Key('closing-impact-steps'),
      semanticsId: 'closing.impact.steps',
      columns: const [
        SimpleColumn('Крок закриття', id: 'step'),
        SimpleColumn('Дт', id: 'dr', width: IntrinsicColumnWidth()),
        SimpleColumn('Кт', id: 'cr', width: IntrinsicColumnWidth()),
        SimpleColumn(
          'Було',
          id: 'before',
          numeric: true,
          width: IntrinsicColumnWidth(),
        ),
        SimpleColumn(
          'Стане',
          id: 'after',
          numeric: true,
          width: IntrinsicColumnWidth(),
        ),
        SimpleColumn(
          'Різниця',
          id: 'delta',
          numeric: true,
          width: IntrinsicColumnWidth(),
        ),
      ],
      rows: [
        for (final s in m.steps)
          for (final (i, c) in s.changes.indexed)
            [
              SimpleCell(i == 0 ? s.label : ''),
              SimpleCell(c.dr),
              SimpleCell(c.cr),
              SimpleCell(Fmt.amount(c.before)),
              SimpleCell(Fmt.amount(c.after)),
              SimpleCell(impactDelta(c.delta)),
            ],
      ],
    ),
    minWidth: 640,
  );

  /// The text of a return line: a numbered line reads «1.1. …», while the
  /// payable and refundable sums have word codes. Line 19.1 holds in its base
  /// column not a base but the amount under п. 200¹.3 ПКУ at the time of filing
  /// (the service field, Порядок № 21 розд. V п. 5 пп. 2); the line says so, so
  /// that the «База» columns do not read as a tax base.
  static String _vatLine(ImpactVatChange v) {
    if (v.code == '19.1') {
      return '19.1. Перевищення від\'ємного значення над сумою за п. 200¹.3 '
          'ПКУ; у графах «База» — сама сума за п. 200¹.3 ПКУ на момент '
          'подання';
    }
    return v.code.startsWith(RegExp(r'\d')) ? '${v.code}. ${v.label}' : v.label;
  }

  Widget _vat(List<ImpactVatChange> vat) => _wide(
    SimpleTable(
      key: const Key('closing-impact-vat'),
      semanticsId: 'closing.impact.vat',
      columns: const [
        SimpleColumn('Рядок', id: 'line'),
        SimpleColumn(
          'База було',
          id: 'baseBefore',
          numeric: true,
          width: IntrinsicColumnWidth(),
        ),
        SimpleColumn(
          'База стане',
          id: 'baseAfter',
          numeric: true,
          width: IntrinsicColumnWidth(),
        ),
        SimpleColumn(
          'ПДВ було',
          id: 'vatBefore',
          numeric: true,
          width: IntrinsicColumnWidth(),
        ),
        SimpleColumn(
          'ПДВ стане',
          id: 'vatAfter',
          numeric: true,
          width: IntrinsicColumnWidth(),
        ),
      ],
      rows: [
        for (final v in vat)
          [
            SimpleCell(_vatLine(v)),
            SimpleCell(Fmt.amount(v.baseBefore)),
            SimpleCell(Fmt.amount(v.baseAfter)),
            SimpleCell(Fmt.amount(v.vatBefore)),
            SimpleCell(Fmt.amount(v.vatAfter)),
          ],
      ],
    ),
    minWidth: 640,
  );
}
