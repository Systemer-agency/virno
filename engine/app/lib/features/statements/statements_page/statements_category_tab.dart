part of 'statements_page.dart';

// --- category ------------------------------------------------------------------

class _CategoryTab extends ConsumerStatefulWidget {
  const _CategoryTab({required this.org, required this.year});

  final String org;
  final int year;

  @override
  ConsumerState<_CategoryTab> createState() => _CategoryTabState();
}

/// The indicators of the category typed on the screen (if empty, those of the
/// books).
typedef _CategoryQuery = ({
  String org,
  int year,
  String? assets,
  String? revenue,
  int? employees,
});

/// `statements.category.get` with the typed indicators.
final _categoryProvider = FutureProvider.autoDispose
    .family<JsonMap, _CategoryQuery>(
      (ref, q) => ref
          .watch(statementsApiProvider)
          .category(
            q.org,
            q.year,
            assets: q.assets,
            revenue: q.revenue,
            employees: q.employees,
          ),
    );

/// The indicators the category is computed by.
FieldMeta _indicator(String name, String label, FieldKind kind) =>
    FieldMeta(name: name, label: label, kind: kind);

class _CategoryTabState extends ConsumerState<_CategoryTab> {
  /// `assets`, `revenue` and `employees`, from which the category is computed.
  final _indicators = FormModel(fields: const []);

  /// The record's `category` (empty means the computed one) and `reason`.
  final _record = FormModel(fields: const []);

  /// The indicators of the last «Розрахувати».
  _CategoryQuery? _query;

  @override
  void dispose() {
    _indicators.dispose();
    _record.dispose();
    super.dispose();
  }

  String? _money(String field) {
    final v = '${_indicators.values[field] ?? ''}'.replaceAll(
      RegExp(r'[\s  ]'),
      '',
    );
    return v.isEmpty ? null : v.replaceAll(',', '.');
  }

  int? get _staff => switch (_indicators.values['employees']) {
    final int n => n,
    final Object v => int.tryParse('$v'.trim()),
    null => null,
  };

  _CategoryQuery get _typed => (
    org: widget.org,
    year: widget.year,
    assets: _money('assets'),
    revenue: _money('revenue'),
    employees: _staff,
  );

  /// «Розрахувати»: the category by the typed indicators.
  Future<String?> _compute() async {
    final q = _typed;
    setState(() => _query = q);
    ref.invalidate(_categoryProvider(q));
    try {
      await ref.read(_categoryProvider(q).future);
    } on Object {
      // Shown in place of the result.
    }
    return null;
  }

  Future<String?> _save() async {
    final v = _record.values;
    final session = _session(context);
    await ref
        .read(statementsApiProvider)
        .setCategory(
          widget.org,
          widget.year,
          category: v['category'] as String?,
          reason: v['reason'] as String?,
          assets: _money('assets'),
          revenue: _money('revenue'),
          employees: _staff,
        );
    // The package belongs to the session, so it is re-read even if the tab is
    // gone.
    _refreshPackage(session, widget.org, '${widget.year}-12-31');
    // Saved, so the record now matches what is stored.
    _record.accept();
    if (!mounted) return null;
    await _compute();
    return 'Категорію на ${widget.year} рік записано';
  }

  @override
  Widget build(BuildContext context) {
    // A new year: the books of that year.
    var query = _query;
    if (query == null || query.year != widget.year || query.org != widget.org) {
      query = _query = (
        org: widget.org,
        year: widget.year,
        assets: null,
        revenue: null,
        employees: null,
      );
    }
    final result = ref.watch(_categoryProvider(query));
    final prev = widget.year - 1;
    // `statements.category.set` for the caller
    final write = methodPermit(ref, StatementsMethods.categorySet);
    // A page that writes typed data: Ctrl+S, and the question
    // before the category typed is lost.
    return UnsavedGuard(
      dirty: () => _record.changed,
      changes: _record,
      save: write.isAllowed
          ? () async {
              await _save();
              return !_record.changed;
            }
          : null,
      discard: () {},
      title: 'Закрити фінансову звітність?',
      message:
          'Категорію підприємства змінено і не записано. Якщо закрити без '
          'запису, зміни буде втрачено.',
      child: ActionHost(
        actions: [
          AppAction(id: 'compute', label: 'Розрахувати', run: _compute),
          AppAction(
            id: 'record',
            label: 'Записати категорію',
            shortcut: AppCommands.save,
            primary: true,
            enabled: write.isAllowed,
            disabledReason: write.reason,
            run: _save,
          ),
        ],
        child: TabOrder.fieldsFirst(
          ListView(
            padding: DsPage.body,
            children: [
              Text(
                'Категорія на ${widget.year} рік визначається за показниками '
                '$prev року: балансова вартість активів (рядок 1300), '
                'чистий дохід (рядок 2000) і середня кількість працівників, — '
                'за двома з трьох критеріїв (Закон № 996-XIV, ст. 2 ч. 2). '
                'Пороги — у євро за середньорічним курсом НБУ. Порожнє поле — '
                'значення з обліку.',
                style: Theme.of(context).textTheme.bodySmall,
              ),
              const SizedBox(height: DsSpace.lg),
              ListenableBuilder(
                listenable: _indicators,
                builder: (context, _) => FormBuilder(
                  fields: [
                    _indicator(
                      'assets',
                      'Активи на 31.12.$prev, грн',
                      FieldKind.amount,
                    ),
                    _indicator(
                      'revenue',
                      'Чистий дохід $prev, грн',
                      FieldKind.amount,
                    ),
                    _indicator(
                      'employees',
                      'Середня кількість працівників',
                      FieldKind.int_,
                    ),
                  ],
                  values: _indicators.values,
                  onChanged: _indicators.set,
                ),
              ),
              const SizedBox(height: DsSpace.md),
              const ActionButtons(only: ['compute']),
              const SizedBox(height: DsSpace.lg),
              AsyncView<JsonMap>(
                value: result,
                compact: true,
                onRetry: () => ref.invalidate(_categoryProvider(query!)),
                data: (json) => _result(context, JsonReader(json)),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _result(BuildContext context, JsonReader r) {
    final theme = Theme.of(context);
    final c = r.mapOr('computation');
    final ind = JsonReader(c).mapOr('indicators');
    final by = JsonReader(c).mapOr('result');
    final recorded = r.optMap('recorded');
    final computed = r.optString('category');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          'Розрахована категорія: ${categoryLabel(StatementsCategory.parse(r.optString('category')))}',
          key: const Key('category-result'),
          style: DsText.strong(context),
        ),
        Text(
          'Найпростіший дозволений склад звітності: '
          '${frameworkLabel(StatementsFramework.parse(r.optString('framework')))}',
        ),
        const SizedBox(height: 6),
        // On a phone, four columns of a quarter of the width each would break
        // «Мікропідпр / иємство» and the amounts mid-word. There the columns
        // take the width of their text and the table scrolls sideways, as a
        // table in a horizontal scroll does (SimpleTable).
        LayoutBuilder(
          builder: (context, box) {
            final narrow = DsBreakpoint.isPhone(box.maxWidth);
            final TableColumnWidth width = narrow
                ? const IntrinsicColumnWidth()
                : const FlexColumnWidth();
            final table = SimpleTable(
              key: const Key('category-criteria'),
              columns: [
                SimpleColumn('Критерій', width: width),
                SimpleColumn('Значення', width: width),
                SimpleColumn('Джерело', width: width),
                SimpleColumn('Категорія за критерієм', width: width),
              ],
              rows: [
                [
                  const SimpleCell('Активи'),
                  SimpleCell(
                    '${_amount(ind['assets']?.toString())} грн '
                    '(${Fmt.amount(r.optDecimal('assetsEur'))} €)',
                  ),
                  SimpleCell(
                    indicatorSourceLabel(
                      StatementsIndicatorSource.parse(c['assetsSource']),
                    ),
                  ),
                  SimpleCell(
                    categoryLabel(StatementsCategory.parse(by['byAssets'])),
                  ),
                ],
                [
                  const SimpleCell('Чистий дохід'),
                  SimpleCell(
                    '${_amount(ind['revenue']?.toString())} грн '
                    '(${Fmt.amount(r.optDecimal('revenueEur'))} €)',
                  ),
                  SimpleCell(
                    indicatorSourceLabel(
                      StatementsIndicatorSource.parse(c['revenueSource']),
                    ),
                  ),
                  SimpleCell(
                    categoryLabel(StatementsCategory.parse(by['byRevenue'])),
                  ),
                ],
                [
                  const SimpleCell('Працівники'),
                  SimpleCell('${ind['employees'] ?? '—'}'),
                  SimpleCell(
                    indicatorSourceLabel(
                      StatementsIndicatorSource.parse(c['employeesSource']),
                    ),
                  ),
                  SimpleCell(
                    categoryLabel(StatementsCategory.parse(by['byEmployees'])),
                  ),
                ],
              ],
            );
            return narrow
                ? SingleChildScrollView(
                    scrollDirection: Axis.horizontal,
                    child: table,
                  )
                : table;
          },
        ),
        Text(
          'Курс євро: ${Fmt.rate(r.optDecimal('rate'))} грн',
          style: theme.textTheme.bodySmall,
        ),
        ServerNotices(
          key: const Key('category-notes'),
          JsonReader(c).notices('notes'),
          dense: true,
        ),
        const SizedBox(height: 10),
        Text(
          recorded == null
              ? 'Категорію на ${widget.year} рік ще не записано'
              : 'Записано: ${categoryLabel(StatementsCategory.parse(recorded['category']))}'
                    '${StatementsCategorySource.parse(recorded['source']) == StatementsCategorySource.manual ? ' (вручну: ${recorded['reason'] ?? ''})' : ''}',
          key: const Key('category-recorded'),
        ),
        const SizedBox(height: DsSpace.md),
        ListenableBuilder(
          listenable: _record,
          builder: (context, _) {
            final manual = _record.values['category'] as String?;
            return FormBuilder(
              fields: [
                FieldMeta(
                  name: 'category',
                  label: 'Категорія для запису',
                  kind: FieldKind.enum_,
                  hint: 'Розрахована',
                  enumValues: [
                    for (final c in StatementsCategory.values)
                      EnumValue(value: c.wire, label: c.label),
                  ],
                ),
                if (manual != null && manual != computed)
                  const FieldMeta(
                    name: 'reason',
                    label: 'Причина відхилення від розрахованої',
                    kind: FieldKind.string,
                    required: true,
                  ),
              ],
              values: _record.values,
              errors: _record.errors,
              onChanged: _record.set,
            );
          },
        ),
        const SizedBox(height: DsSpace.md),
        const ActionButtons(only: ['record']),
      ],
    );
  }
}
