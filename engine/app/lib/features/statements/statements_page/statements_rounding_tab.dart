part of 'statements_page.dart';

// --- rounding ------------------------------------------------------------------

class _RoundingTab extends ConsumerStatefulWidget {
  const _RoundingTab({required this.org, required this.package});

  final String org;
  final StatementsPackage package;

  @override
  ConsumerState<_RoundingTab> createState() => _RoundingTabState();
}

class _RoundingTabState extends ConsumerState<_RoundingTab> {
  final _formKey = GlobalKey<FormBuilderState>();

  /// The manual correction: `form`, `column`, `line`, `delta` (`1`, `-1`, or
  /// `0` to cancel) and `reason`.
  final _model = FormModel(fields: const [], initial: const {'delta': '1'});

  StatementsPackage get p => widget.package;

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  List<StatementForm> get _forms => [
    for (final f in p.forms)
      if (f.valueLines.isNotEmpty) f,
  ];

  /// The fields of the correction for [form] among [forms].
  List<FieldMeta> _fields(List<StatementForm> forms, StatementForm form) => [
    FieldMeta(
      name: 'form',
      label: 'Форма',
      kind: FieldKind.enum_,
      enumValues: [
        for (final f in forms) EnumValue(value: f.form, label: f.display),
      ],
    ),
    FieldMeta(
      name: 'column',
      label: 'Графа',
      kind: FieldKind.enum_,
      enumValues: [
        for (final c in form.columns) EnumValue(value: c.key, label: c.label),
      ],
    ),
    FieldMeta(
      name: 'line',
      label: 'Рядок',
      kind: FieldKind.enum_,
      enumValues: [
        for (final l in form.valueLines)
          EnumValue(value: l.code, label: '${l.code} ${l.label}'),
      ],
    ),
    const FieldMeta(
      name: 'delta',
      label: 'Коригування',
      kind: FieldKind.enum_,
      enumValues: [
        EnumValue(value: '1', label: '+1 одиниця'),
        EnumValue(value: '-1', label: '−1 одиниця'),
        EnumValue(value: '0', label: 'Скасувати'),
      ],
    ),
    const FieldMeta(name: 'reason', label: 'Причина', kind: FieldKind.string),
  ];

  void _onChanged(
    String field,
    Object? value, {
    String? repr,
    required bool commit,
  }) {
    _model.set(field, value, repr: repr, commit: commit);
    // Another form has other columns and lines.
    if (field == 'form') {
      _model
        ..set('column', null)
        ..set('line', null);
    }
  }

  /// Shows the message under [field] and moves focus there.
  String? _refuse(String field, String message) {
    _model.errors = ValidationErrors([
      ValidationError(message: message, path: [field]),
    ]);
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _formKey.currentState?.focusFirstError(),
    );
    return null;
  }

  Future<String?> _submit(StatementForm form) async {
    final v = _model.values;
    final column = (v['column'] as String?) ?? form.columns.firstOrNull?.key;
    final line = v['line'] as String?;
    final delta = int.tryParse('${v['delta'] ?? '1'}') ?? 1;
    final reason = '${v['reason'] ?? ''}';
    if (column == null) return _refuse('column', 'Виберіть графу');
    if (line == null) return _refuse('line', 'Виберіть рядок');
    if (delta != 0 && reason.trim().isEmpty) {
      return _refuse('reason', 'Вкажіть причину ручного коригування');
    }
    final session = _session(context);
    await ref
        .read(statementsApiProvider)
        .setRoundingAdjustment(
          org: widget.org,
          form: form.form,
          to: p.to,
          column: column,
          line: line,
          delta: delta,
          reason: reason,
        );
    _model
      ..set('reason', null)
      // Saved, so what the tab holds now is stored.
      ..accept();
    _refreshPackage(session, widget.org, p.to);
    return delta == 0
        ? 'Коригування рядка $line скасовано'
        : 'Округлення рядка $line скориговано на '
              '${delta > 0 ? '+1' : '−1'}';
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final forms = _forms;
    if (forms.isEmpty) {
      return const EmptyState(message: 'Форм з рядками немає');
    }
    final notes = p.roundingNotes;
    return ListenableBuilder(
      listenable: _model,
      builder: (context, _) {
        final values = _model.values;
        final form =
            forms.where((f) => f.form == values['form']).firstOrNull ??
            forms.first;
        final column =
            form.columns
                .where((c) => c.key == values['column'])
                .firstOrNull
                ?.key ??
            form.columns.firstOrNull?.key;
        final line = form.valueLines.any((l) => l.code == values['line'])
            ? values['line']
            : null;
        // `statements.roundingAdjustment.set` for the caller
        final write = methodPermit(ref, StatementsMethods.roundingSet);
        // A page that writes typed data: Ctrl+S, and the question
        // before the reason typed is lost.
        return UnsavedGuard(
          dirty: () => '${_model.values['reason'] ?? ''}'.trim().isNotEmpty,
          changes: _model,
          save: write.isAllowed
              ? () async {
                  await _submit(form);
                  return '${_model.values['reason'] ?? ''}'.trim().isEmpty;
                }
              : null,
          discard: () {},
          title: 'Закрити фінансову звітність?',
          message:
              'Причину коригування округлення вказано, а коригування не '
              'записано. Якщо закрити без запису, його буде втрачено.',
          child: ActionHost(
            actions: [
              AppAction(
                id: 'submit',
                label: 'Записати коригування',
                shortcut: AppCommands.save,
                primary: true,
                enabled: write.isAllowed,
                disabledReason: write.reason,
                run: () => _submit(form),
              ),
            ],
            child: TabOrder.fieldsFirst(
              ListView(
                padding: DsPage.body,
                children: [
                  Text(
                    'Подані значення округлюються до одиниці форми так, щоб '
                    'підсумки дорівнювали сумі складових (алгоритм R). Якщо '
                    'різницю не вдалося розподілити, програма попереджає '
                    '«різницю округлення рядка … не вдалося розподілити»: '
                    'скоригуйте один зі складових рядків на ±1 одиницю із '
                    'зазначенням причини (НП(С)БО 1, розд. I п. 3).',
                    style: theme.textTheme.bodySmall,
                  ),
                  const SizedBox(height: DsSpace.md),
                  Text(
                    'Попередження і коригування',
                    style: SectionTitle.styleOf(context),
                  ),
                  if (notes.isEmpty)
                    const Padding(
                      padding: EdgeInsets.symmetric(vertical: DsSpace.sm),
                      child: Text(
                        'Нерозподілених різниць округлення і ручних коригувань '
                        'немає.',
                        key: Key('rounding-none'),
                      ),
                    )
                  else
                    DiagnosticList(
                      diagnostics: [for (final n in notes) n.diagnostic],
                      shrinkWrap: true,
                    ),
                  const SizedBox(height: DsSpace.lg),
                  Text(
                    'Ручне коригування',
                    style: SectionTitle.styleOf(context),
                  ),
                  const SizedBox(height: DsSpace.sm),
                  FormBuilder(
                    key: _formKey,
                    fields: _fields(forms, form),
                    values: {
                      ...values,
                      'form': form.form,
                      'column': column,
                      'line': line,
                    },
                    errors: _model.errors,
                    onChanged: _onChanged,
                  ),
                  const SizedBox(height: DsSpace.md),
                  const ActionButtons(),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}
