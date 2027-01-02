part of 'setup_wizard_page.dart';

/// The field groups of «Реквізити» besides «Основне» (the name, the codes, the
/// tax office, the address), in Enter order: the form lays the groups out in
/// columns, each group's fields in their own rows. Each signatory is a separate
/// group, so the name and РНОКПП make one row whatever the width (in one group
/// of signatories, a wide column would put the accountant's name beside the
/// director's РНОКПП).
const _directorFacet = 'Підпис керівника';
const _accountantFacet = 'Підпис головного бухгалтера';
const _addressFacet = 'Коди території й контакти';
const _englishFacet = 'Для документів англійською';

/// The «Реквізити» step: the requisites, the tax office and the tables of bank
/// accounts and kinds of activity.
extension _RequisitesStep on _SetupWizardPageState {
  Widget _requisitesStep() {
    final codePath = 'requisites.code';
    final code = d.str(codePath);
    final codeWarning = d.isFop ? rnokppWarning(code) : edrpouWarning(code);
    // The fields take their own height (scrolling when the window is low), and
    // the tables of bank accounts and kinds of activity fill the rest of the
    // window below, like the table parts of a catalog card; they keep at least
    // [_SetupWizardPageState._tablesMinHeight].
    return LayoutBuilder(
      builder: (context, box) {
        // A phone (as in the forms, FormBody.flowsIn) or a window too low for
        // two rows of fields above the tables (a phone held sideways would show
        // no field): one scroll of the fields, then the tables at their least
        // height, with a strip of the step left in sight to scroll it by.
        if (FormBody.flowsIn(context) ||
            box.maxHeight - _SetupWizardPageState._tablesMinHeight <
                FormBody.fieldsInSight) {
          return SingleChildScrollView(
            key: const Key('setup-requisites-scroll'),
            padding: const EdgeInsets.only(top: DsForm.labelRoom),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _requisiteFields(code, codeWarning),
                const SizedBox(height: DsSpace.sm),
                SizedBox(
                  height: math.min(
                    _SetupWizardPageState._tablesMinHeight,
                    math.max(
                      _SetupWizardPageState._tablesLeastHeight,
                      box.maxHeight - FormBody.flowGrip,
                    ),
                  ),
                  child: _requisitesTables(),
                ),
              ],
            ),
          );
        }
        return _requisitesPanes(box, code, codeWarning);
      },
    );
  }

  Widget _requisitesPanes(
    BoxConstraints box,
    String code,
    String? codeWarning,
  ) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: math.max(
              0,
              box.maxHeight - _SetupWizardPageState._tablesMinHeight,
            ),
          ),
          child: SingleChildScrollView(
            // Room for the outline of a first field with the keyboard.
            padding: const EdgeInsets.only(top: DsForm.labelRoom),
            child: _requisiteFields(code, codeWarning),
          ),
        ),
        const SizedBox(height: DsSpace.sm),
        Expanded(child: _requisitesTables()),
      ],
    );
  }

  /// The requisites on the core form. The fields are the wizard's own, not the
  /// model's `organization` card: whether they are required depends on the kind
  /// of the subject (the signatories of a legal entity), and the draft keeps
  /// them at its own paths ([setupRequest] maps them). The labels and hints
  /// that depend on the kind are the card's, worded for the draft
  /// ([SetupDraft.orgField]): «РНОКПП» for a ФОП, «Код ЄДРПОУ» for a legal
  /// entity.
  Widget _requisiteFields(String code, String? codeWarning) {
    const codePath = 'requisites.code';
    final fop = d.isFop;
    final codeField = d.orgField('edrpou');
    final directorLabel = d.orgLabel('directorName', 'Підписант');
    final hasTaxOffice = (ref.watch(catalogTypesProvider).value ?? const [])
        .any((t) => t.code == 'tax_office');
    String? rnokpp(String path) {
      final v = d.str(path);
      return v.trim().length >= 10 ? rnokppWarning(v) : null;
    }

    final fields = [
      setupTextField(
        'requisites.fullName',
        'Повне найменування',
        required: true,
      ),
      setupTextField(
        'requisites.shortName',
        'Скорочене найменування',
        required: true,
      ),
      setupTextField(
        codePath,
        codeField?.label ?? 'Код',
        required: true,
        hint: codeField?.hint,
        semantic: fop ? FieldSemantic.rnokpp : FieldSemantic.edrpou,
      ),
      if (!fop)
        setupTextField(
          'requisites.kopfg',
          'Код за КОПФГ',
          hint: '240',
          semantic: FieldSemantic.code,
          pattern: r'^\d{3}$',
        ),
      // The «Контролюючий орган» (ДПІ) is a `tax_office` catalog item; its code
      // is needed for the XML headers (`C_REG`, `C_RAJ`). A reference field: F4
      // opens the choice, Enter on a chosen office moves on.
      if (hasTaxOffice)
        const FieldMeta(
          name: 'requisites.taxOffice',
          label: 'Контролюючий орган (ДПІ)',
          kind: FieldKind.ref,
          refType: 'tax_office',
        ),
      // One line: Enter goes to the next field. A ФОП has no «юридична адреса»:
      // the tax address is the place of residence (ПКУ п. 45.2), as the card
      // words it.
      setupTextField(
        'requisites.address',
        d.orgLabel('address', 'Адреса'),
        required: true,
      ),
      // One person's name and РНОКПП stand together in a separate group and
      // follow each other on Enter: «Керівник» → «РНОКПП керівника» → «Головний
      // бухгалтер» → «РНОКПП бухгалтера», like «Відповідальні особи» in BAS (in
      // the flow of one group the director's РНОКПП would stand beside the
      // accountant, and the accountant's would be up by the name of the
      // enterprise). The labels of the codes are short enough for one track, so
      // a name and its code make one row even of the narrowest column.
      setupTextField(
        'requisites.directorName',
        directorLabel,
        required: !fop,
        hint: signatoryNameHelper,
        facet: fop ? null : _directorFacet,
      ),
      // A ФОП signs with the РНОКПП above, so there is no second field for the
      // same number; [setupRequest] sends it as the signer's.
      if (!fop)
        setupTextField(
          'requisites.directorRnokpp',
          'РНОКПП керівника',
          hint: '10 цифр',
          semantic: FieldSemantic.rnokpp,
          facet: _directorFacet,
        ),
      if (!fop)
        setupTextField(
          'requisites.accountantName',
          'Головний бухгалтер',
          required: true,
          hint: signatoryNameHelper,
          facet: _accountantFacet,
        ),
      if (!fop)
        setupTextField(
          'requisites.accountantRnokpp',
          'РНОКПП бухгалтера',
          hint: '10 цифр',
          semantic: FieldSemantic.rnokpp,
          facet: _accountantFacet,
        ),
      setupTextField(
        'requisites.zip',
        'Поштовий індекс',
        hint: '01001',
        semantic: FieldSemantic.code,
        pattern: r'^\d{5}$',
        facet: _addressFacet,
      ),
      setupTextField(
        'requisites.katottg',
        'Код КАТОТТГ',
        hint: 'UA + 17 цифр',
        facet: _addressFacet,
      ),
      if (!fop)
        setupTextField(
          'requisites.koatuu',
          'Код КОАТУУ (для фінансової звітності)',
          hint: '10 цифр',
          semantic: FieldSemantic.code,
          pattern: r'^\d{9,10}$',
          facet: _addressFacet,
        ),
      setupTextField(
        'requisites.phone',
        'Телефон',
        hint: '+380 44 000 0000',
        semantic: FieldSemantic.phone,
        facet: _addressFacet,
      ),
      setupTextField(
        'requisites.email',
        'Електронна пошта',
        hint: 'info@example.com',
        semantic: FieldSemantic.email,
        facet: _addressFacet,
      ),
      // The requisites for the forms printed in English (рахунок, акт
      // нерезиденту, акт звірки): without them the form is translated and the
      // rest is in Latin letters.
      setupTextField(
        'requisites.nameEn',
        'Найменування англійською',
        facet: _englishFacet,
        hint:
            'Для документів англійською: LIMITED LIABILITY COMPANY «PIXEL '
            'LAB». Порожньо — організаційна форма англійською, решта '
            'латиницею',
      ),
      setupTextField(
        'requisites.addressEn',
        'Адреса англійською',
        hint: '41 Dmytrivska St., Kyiv, 01054, Ukraine. Порожньо — латиницею',
        facet: _englishFacet,
      ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _form(
          fields,
          reprs: {'requisites.taxOffice': d.str('requisites.taxOfficeName')},
          // The check digit of ЄДРПОУ / РНОКПП only gives a warning: the code
          // is saved anyway (the note below says so).
          warnings: {
            codePath: code.length >= (fop ? 10 : 8) ? codeWarning : null,
            // The codes the reports take, before any report is made.
            'requisites.katottg': katottgWarning(d.str('requisites.katottg')),
            'requisites.directorName': signatoryNameWarning(
              directorLabel,
              d.str('requisites.directorName'),
            ),
            if (!fop)
              'requisites.accountantName': signatoryNameWarning(
                'Головний бухгалтер',
                d.str('requisites.accountantName'),
              ),
            if (!fop) ...{
              'requisites.koatuu': d.str('requisites.koatuu').trim().isEmpty
                  ? koatuuMissingWarning
                  : null,
              'requisites.directorRnokpp': rnokpp('requisites.directorRnokpp'),
              'requisites.accountantRnokpp': rnokpp(
                'requisites.accountantRnokpp',
              ),
            },
          },
          after: {
            'requisites.fullName': (v, _) {
              final short = d.str('requisites.shortName');
              if (short.isEmpty || short == _autoShort) {
                final value = _SetupWizardPageState.shortNameOf('${v ?? ''}');
                d.set('requisites.shortName', value);
                _autoShort = value;
              }
            },
            'requisites.taxOffice': (_, repr) =>
                d.set('requisites.taxOfficeName', repr),
          },
        ),
        _note(
          'Контрольний розряд ЄДРПОУ і РНОКПП перевіряється попередженням: запис '
          'не блокується. Банківський рахунок не обов\'язковий; IBAN рахунку '
          'перевіряється одразу в рядку таблиці (ISO 13616: UA і 27 цифр, '
          'контрольна сума mod 97) — рахунок з неправильним IBAN не буде '
          'створено, бо банк не виконає платіж. Види діяльності — класи КВЕД '
          '(ДК 009:2010), '
          '${AppCommands.byInput(context, keys: 'F4 — вибір з класифікатора', touch: 'вибір — з класифікатора')}; '
          'один з них основний. ПІБ '
          'потрібні для підписів первинних документів (Закон № 996-XIV ст. 9).',
        ),
      ],
    );
  }

  /// The IBAN rules of the server's model of a bank account (the one IBAN
  /// policy, `meta.catalogTypes[bank_account].livr`); `null` means the client's
  /// copy of the same rules ([ibanFieldRules]).
  Object? _ibanRules(List<CatalogTypeMeta> types) => catalogFieldRules(
    types.where((t) => t.code == 'bank_account').firstOrNull?.livrItem,
    'iban',
  );

  /// The table parts of «Реквізити»: the bank accounts (each entered once,
  /// here; the balances refer to its rows) and the kinds of activity (classes
  /// of КВЕД, one main). The catalog card grid edits them (Ins, Del, F2, F4);
  /// the columns are the fields of the server's model: the catalog
  /// `bank_account` and the table `activities` of `organization`.
  Widget _requisitesTables() {
    final types =
        ref.watch(catalogTypesProvider).value ?? const <CatalogTypeMeta>[];
    final meta = requisitesTablesMeta(types);
    final rules = _ibanRules(types);
    final source = _RequisitesTableSource(
      meta: meta,
      item: () => CatalogItem(
        name: '',
        data: {
          bankAccountsTable: bankRows(d),
          activitiesTable: activityRows(d),
        },
      ),
      update: (next, {changed}) {
        d
          ..setRows('requisites.$bankAccountsTable', [
            for (final r in catalogTableRows(next.data, bankAccountsTable))
              {...r, 'uid': r['uid'] ?? 'b${++_bankUid}'},
          ])
          ..setRows(
            'requisites.$activitiesTable',
            catalogTableRows(next.data, activitiesTable),
          );
        _changed(changed);
        unawaited(_resolveActivityCodes());
        unawaited(_resolveBankNames());
      },
      errors: () => {
        // live: what is typed; an empty IBAN or a missing main kind once
        // «Далі» checked the step
        for (final e in bankAccountProblems(d, ibanRules: rules).entries)
          if (_check != null || !_blankCell(e.key)) e.key: e.value,
        if (_check != null) ...activityProblems(d),
        ..._fieldErrors,
      },
      choice: () => (
        form: ChoiceForm.catalog('organization'),
        field: '',
        table: null,
        org: null,
        date: d.str('start.date').isEmpty ? null : d.str('start.date'),
        values: const <String, Object?>{},
        row: null,
      ),
    );
    return CatalogTablesPanel(
      key: _tablesKey,
      tables: meta.tables,
      source: source,
    );
  }

  /// Whether the cell `bankAccounts[i].iban` of [key] is empty.
  bool _blankCell(String key) {
    final m = RegExp(r'^bankAccounts\[(\d+)\]').firstMatch(key);
    final rows = bankRows(d);
    final i = int.tryParse(m?.group(1) ?? '');
    if (i == null || i >= rows.length) return false;
    return (rows[i]['iban']?.toString().trim() ?? '').isEmpty;
  }
}

/// The «Реквізити» tables held as an `organization` form. The kinds of activity
/// are its table, but a bank account is an item of the `bank_account` catalog,
/// so the choice of its cells (the currency) is asked of that card with the row
/// as its data. The server's `organization` has no table `bankAccounts`, and
/// asked that way it would reject the picker («поле «bankAccounts.currency» не
/// знайдено у формі «catalog:organization»»).
class _RequisitesTableSource extends CatalogTableSource {
  _RequisitesTableSource({
    required super.meta,
    required super.item,
    required super.update,
    required super.errors,
    required super.choice,
  });

  @override
  ChoiceRequest choiceFor(String table, int row, String field) {
    final base = super.choiceFor(table, row, field);
    if (table != bankAccountsTable) return base;
    return (
      form: ChoiceForm.catalog('bank_account'),
      field: field,
      table: null,
      org: base.org,
      date: base.date,
      values: {...?base.row},
      row: null,
    );
  }
}
