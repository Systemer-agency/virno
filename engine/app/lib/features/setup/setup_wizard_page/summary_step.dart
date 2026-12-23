part of 'setup_wizard_page.dart';

/// Step «Підсумок».
extension _SummaryStep on _SetupWizardPageState {
  Widget _summaryStep() {
    final theme = Theme.of(context);
    final preview = _freshPreview;
    final form = legalForms.where((f) => f.$1 == d.legalForm).firstOrNull?.$2;
    // Tuples (the name of the pair in the semantics tree, the label, the value)
    // by the step they are entered on; the lines of the module parts follow the
    // core lines of their step.
    final core = <SetupStep, List<(String, String, String)>>{
      SetupStep.kind: [('legalForm', 'Вид суб\'єкта', form ?? '—')],
      SetupStep.requisites: [
        ('fullName', 'Найменування', d.str('requisites.fullName')),
        ('shortName', 'Скорочене', d.str('requisites.shortName')),
        // The card's label for the kind of the draft.
        ('code', d.orgLabel('edrpou', 'Код'), d.str('requisites.code')),
        ('address', 'Адреса', d.str('requisites.address')),
        (
          'activities',
          'Види діяльності',
          activityRows(d).isEmpty
              ? 'не вказано'
              : [
                  for (final (i, r) in activitiesMainFirst(d).indexed)
                    '${(r['kved\$'] ?? activityCode(r))}${i == 0 ? ' (основний)' : ''}',
                ].join('; '),
        ),
        (
          'bankAccounts',
          'Банківські рахунки',
          bankRows(d).isEmpty
              ? 'немає'
              : [for (final r in bankRows(d)) bankRowLabel(r)].join('; '),
        ),
      ],
      SetupStep.tax: [
        (
          'taxSystem',
          'Система оподаткування',
          // The labels of the server (`setup.taxOption.list`).
          switch (d.taxSystemOption) {
            final s? => [
              s.label,
              ?s.rate(d.str('tax.singleTaxRate'))?.label,
            ].join(', '),
            null => d.taxSystem,
          },
        ),
        if (d.registrationDate case final r?)
          ('registrationDate', 'Дата державної реєстрації', Fmt.date(r)),
        if (diiaCityResident(d))
          (
            'diiaCity',
            'Дія Сіті',
            [
              'резидент з ${Fmt.date(d.str('tax.diiaCityStatusDate'))}',
              d.diiaCityProfitRegime == ProfitRegime.special
                  ? 'податок на виведений капітал з ${Fmt.date(d.str('tax.diiaCitySpecialFrom').isEmpty ? quarterAfter(d.str('tax.diiaCityStatusDate')) : d.str('tax.diiaCitySpecialFrom'))}'
                  : 'загальні умови оподаткування прибутку',
              if (d.flag('tax.diiaCityStartup')) 'статус набуто за ч. 3 ст. 5',
              if (d.flag('tax.diiaCityDefenceCity'))
                'одночасно резидент Дефенс Сіті',
            ].join(', '),
          ),
      ],
      SetupStep.policy: [
        if (!d.isFop) ...[
          (
            'inventoryMethod',
            'Оцінка запасів',
            switch (InventoryMethod.parse(d.str('policy.inventoryMethod'))) {
              InventoryMethod.average => 'середньозважена',
              InventoryMethod.fifo || null => 'ФІФО',
            },
          ),
          (
            'reportingFramework',
            'Фінзвітність',
            // If no statements are chosen, the small ones are used, as
            // `org.create` gets them.
            (d.reportingFramework ?? ReportingFramework.small).forms,
          ),
        ],
      ],
      SetupStep.start: [
        ('start', 'Початок обліку', d.startPeriod?.label ?? '—'),
      ],
    };
    final deferred = lockDeferredOf(d);
    final rows = <(String, String, String)>[
      for (final step in d.parts.steps) ...[
        ...?core[step],
        for (final p in d.parts.at(step))
          for (final r in p.summary?.call(d) ?? const <SetupSummaryRow>[])
            (r.id, r.label, r.value),
      ],
      (
        'lockDate',
        'Дата заборони змін',
        setsLockDate(d)
            ? Fmt.date(d.balancesDate)
            : deferred != null && d.flag('start.setLockDate')
            ? deferred
            : 'не встановлювати',
      ),
    ];
    return ListView(
      children: [
        Text('Перевірте дані', style: DsText.title(context)),
        const SizedBox(height: 8),
        // `status:setup-summary.<name>`: a pair read by its address
        KeyValueList(
          semanticsId: 'setup-summary',
          items: [for (final (id, k, v) in rows) KeyValue(k, v, id: id)],
        ),
        const SizedBox(height: 16),
        // What «Створити» posts, as the server posts it (`setup.preview`): the
        // balance documents with their entries and the warnings; the client
        // computes none of them.
        SectionTitle(
          'Проводки документів залишків на ${Fmt.date(d.balancesDate)}',
        ),
        const SizedBox(height: 8),
        if (_previewErrorLines case final lines when lines.isNotEmpty)
          withSemanticsId(
            'status:setup-preview-errors',
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final l in lines)
                  Text(l, style: TextStyle(color: theme.colorScheme.error)),
                if (_previewFailure != null)
                  Align(
                    alignment: Alignment.centerLeft,
                    child: TextButton(
                      key: const Key('setup-preview-retry'),
                      onPressed: () => unawaited(_runPreview()),
                      child: const Text('Перерахувати'),
                    ),
                  ),
              ],
            ),
          )
        else if (preview == null)
          const Text('Проводки рахує сервер…')
        else if (preview.postings.isEmpty)
          const Text('Залишків не введено.')
        else
          _postingsTable(
            preview.postings,
            key: const Key('setup-entries'),
            semanticsId: 'setup-entries',
          ),
        if (preview != null && preview.warnings.isNotEmpty) ...[
          const SizedBox(height: 8),
          withSemanticsId(
            'status:setup-preview-warnings',
            ServerNotices(
              key: const Key('setup-preview-warnings'),
              preview.warnings,
              dense: true,
            ),
          ),
        ],
        const SizedBox(height: 16),
        Text(
          'Після «Створити» однією дією буде створено: організацію, '
          'облікову політику з дати початку, банківські рахунки, «Основну '
          'касу»${d.flag('profile.hasInventory') ? ', «Основний склад»' : ''}, '
          'субрахунки, проведений документ залишків і дату заборони змін (якщо '
          'вибрано). Якщо щось не вдасться, не буде створено нічого.',
          style: theme.textTheme.bodySmall,
        ),
      ],
    );
  }
}
