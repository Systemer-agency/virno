part of 'setup_wizard_page.dart';

/// The «Закриття періоду» options that the step «Система оподаткування» asks
/// together with the tax system they depend on (the period of the profit tax,
/// ПКУ п. 137.4, 137.5; the tax differences, пп. 134.1.1): this step does not
/// ask them again ([setupPolicy] sends them from there).
const _askedOnTaxStep = {
  'closing.profitTaxPeriod',
  'closing.applyTaxDifferences',
};

/// The initial values the step has put into a draft, by option: an option the
/// user emptied or changed is not filled again while the wizard is open; a
/// value the step put follows the typical value of the profile
/// (`setup.profileDefault.get`: «Є виробництво» → the weighted average).
final _autoValues = Expando<Map<String, Object?>>('policy defaults');

/// Step «Облікова політика» and the profile of activity.
extension _PolicyStep on _SetupWizardPageState {
  Widget _policyStep() {
    final assets = Decimal.tryParse(d.str('policy.categoryAssetsEur'));
    final revenue = Decimal.tryParse(d.str('policy.categoryRevenueEur'));
    final staff = int.tryParse(d.str('policy.categoryEmployees'));
    final category = enterpriseCategory(
      assetsEur: assets,
      revenueEur: revenue,
      employees: staff,
    );
    // The proposed composition of the statements is filled in while the
    // user has not chosen another one.
    if (category != null) {
      final suggested = frameworkForCategory(category).wire;
      final current = d.str('policy.reportingFramework');
      if (current.isEmpty || current == _autoFramework) {
        d.set('policy.reportingFramework', suggested);
        _autoFramework = suggested;
      }
    }
    // A separate subtree: the fields of this step are not the elements of the
    // step before it, so focus goes to its first option, the first field on the
    // screen (the wizard focuses the first node of the step).
    return Column(
      key: const ValueKey('setup-policy-step'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _policyOptions(),
        const SizedBox(height: 12),
        SectionTitle(
          'Категорія підприємства (Закон № 996-XIV ч. 2 ст. 2: 2 з 3 критеріїв)',
        ),
        const SizedBox(height: 8),
        _fields([
          _amountText(
            'policy.categoryAssetsEur',
            'Балансова вартість активів, євро',
            width: 260,
          ),
          _amountText(
            'policy.categoryRevenueEur',
            'Чистий дохід, євро',
            width: 220,
          ),
        ]),
        const SizedBox(height: 12),
        _form(const [
          FieldMeta(
            name: 'policy.categoryEmployees',
            label: 'Середня кількість працівників',
            kind: FieldKind.int_,
          ),
        ]),
        _note(
          category == null
              ? 'Заповніть три показники за попередній рік (у євро за '
                    'середньорічним курсом НБУ), щоб визначити категорію.'
              : 'Категорія: ${category.setupLabel}. Пропонований склад '
                    'звітності — ${frameworkForCategory(category).forms}.',
        ),
        _form([
          setupListField(
            'policy.reportingFramework',
            'Склад фінансової звітності',
            [for (final f in ReportingFramework.values) (f.wire, f.setupLabel)],
          ),
        ]),
        const SizedBox(height: 12),
        SectionTitle('Профіль діяльності (керує розділами програми)'),
        _profileFlags(),
      ],
    );
  }

  /// The profile flags the wizard asks: those of the organization card (its
  /// fields, labels and order from `meta.catalogTypes`, so the card and the
  /// wizard share one text) that the server says switch something on for the
  /// draft's profile ([SetupDraft.asksFlag]; a ФОП too is asked «Є власне
  /// виробництво» and «Є основні засоби і НМА»).
  Widget _profileFlags() {
    final card = (ref.watch(catalogTypesProvider).value ?? const [])
        .where((t) => t.code == 'organization')
        .firstOrNull;
    return _form([
      for (final f in card?.fields ?? const <FieldMeta>[])
        if (setupProfileFlags.contains(f.name) && d.asksFlag(f.name))
          setupFlagField('profile.${f.name}', f.label, hint: f.hint),
    ]);
  }

  /// The accounting policy options the wizard asks: those of
  /// `meta.policyOptions` with `setup: true` that apply to the draft
  /// ([setupAsksPolicyOption]) and are not asked on the tax step, by their
  /// sections. They use the form editors by their metadata, each named by its
  /// path in the draft ([setupPolicyPath]); [_fillPolicyDefaults] puts the
  /// initial values. A table option (rows of parts) has no form editor: it is
  /// filled in «Облікова політика» after the creation.
  Widget _policyOptions() => AsyncView<List<PolicyOptionMeta>>(
    value: ref.watch(policyOptionsProvider),
    compact: true,
    onRetry: () => ref.invalidate(policyOptionsProvider),
    data: (all) {
      final asked = [
        for (final o in all)
          if (!_askedOnTaxStep.contains(o.id) && setupAsksPolicyOption(o, d)) o,
      ];
      _fillPolicyDefaults(asked);
      final policy = switch (d.get('policy')) {
        final Map<String, Object?> m => m,
        _ => const <String, Object?>{},
      };
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final (label, options) in _policySections(asked)) ...[
            SectionTitle(label),
            const SizedBox(height: 8),
            _form([
              for (final o in options)
                if (!_isTableOption(o) &&
                    o.field.isVisibleIn(o.sectionOf(policy)))
                  _stepField(o),
            ]),
            for (final o in options)
              if (_isTableOption(o) && o.field.isVisibleIn(o.sectionOf(policy)))
                _note(
                  '«${o.field.label}» заповніть після створення організації: '
                  '«Налаштування → Період і облікова політика».',
                ),
            const SizedBox(height: 12),
          ],
        ],
      );
    },
  );

  /// Puts the initial value of each option of [asked] into the draft: the
  /// typical value the server declares for a new organization of its profile
  /// (`setup.profileDefault.get`), else the option's default. It goes only into
  /// an option the draft does not have, or one that still holds the value the
  /// step put ([_autoValues]).
  void _fillPolicyDefaults(List<PolicyOptionMeta> asked) {
    final auto = _autoValues[d.data] ??= <String, Object?>{};
    final typical = d.defaultsNow;
    for (final o in asked) {
      final path = setupPolicyPath(o);
      final current = d.get(path);
      final put = auto.containsKey(o.id);
      final untouched = put && jsonEncode(current) == jsonEncode(auto[o.id]);
      if (!(current == null && !put) && !untouched) continue;
      final initial = typical?.policyValue(o.key) ?? o.field.defaultValue;
      if (initial == null) continue;
      d.set(path, deepCopyJson(initial));
      auto[o.id] = deepCopyJson(initial);
    }
  }

  /// [options] by section (`moduleLabel`): the sections in the order they have
  /// in the accounting policy order, the options of a section by their clauses,
  /// those of a group after its numbered option.
  static List<(String, List<PolicyOptionMeta>)> _policySections(
    List<PolicyOptionMeta> options,
  ) {
    final bySection = <String, List<PolicyOptionMeta>>{};
    for (final o in options) {
      (bySection[o.moduleLabel] ??= []).add(o);
    }
    int sectionNo(List<PolicyOptionMeta> list) => [
      for (final o in list)
        if (o.clause case final c? when c.sectionNo > 0) c.sectionNo,
    ].fold(1 << 20, math.min);
    final sections = bySection.entries.toList()
      ..sort((a, b) => sectionNo(a.value).compareTo(sectionNo(b.value)));
    return [
      for (final MapEntry(:key, :value) in sections) (key, _byClause(value)),
    ];
  }

  /// The options of a section by their clauses; a group option without its own
  /// clause comes right after the group's numbered option, the rest after the
  /// numbered ones, in the server's order.
  static List<PolicyOptionMeta> _byClause(List<PolicyOptionMeta> list) {
    final numbered = list.where((o) => o.clause != null).toList()
      ..sort((a, b) => PolicyClauseMeta.compare(a.clause!, b.clause!));
    final anchored = {for (final o in numbered) ?o.group};
    bool follows(PolicyOptionMeta o) =>
        o.clause == null && anchored.contains(o.group);
    final placed = <String>{};
    return [
      for (final o in numbered) ...[
        o,
        if (o.group case final g? when placed.add(g))
          ...list.where((x) => follows(x) && x.group == g),
      ],
      ...list.where((o) => o.clause == null && !follows(o)),
    ];
  }

  /// A table option: rows of parts (`COMPOSITE`, `multiple`).
  static bool _isTableOption(PolicyOptionMeta o) =>
      o.field.kind == FieldKind.composite && o.field.multiple;

  /// The field of option [o] on the step's form, named by its path in the
  /// draft. Its conditions read the names of its section, not the draft paths:
  /// the step applies `visibleWhen` itself ([_policyOptions]), and the server
  /// checks the rest when the organization is created.
  static FieldMeta _stepField(PolicyOptionMeta o) => FieldMeta.fromJson(
    {...o.field.toJson(), 'name': setupPolicyPath(o)}
      ..remove('visibleWhen')
      ..remove('requiredWhen')
      ..remove('readOnlyWhen'),
  );
}
