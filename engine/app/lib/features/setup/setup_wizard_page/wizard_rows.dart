part of 'setup_wizard_page.dart';

/// The rows of the balances and of the subaccounts.
extension _WizardRows on _SetupWizardPageState {
  // --- balances --------------------------------------------------------------

  void _addRow(String path, JsonMap init) {
    final rows = d.rows(path);
    rows.add({'uid': '${++_uid}', ...init});
    d.setRows(path, rows);
    _changed();
  }

  void _removeRow(String path, JsonMap row) {
    final rows = d.rows(path)..removeWhere((r) => r['uid'] == row['uid']);
    d.setRows(path, rows);
    _changed();
  }

  /// A text or number box of a row, with the form editor ([FieldEditor]): a
  /// number is typed without grouping and shown grouped once left, Enter moves
  /// on, and a key typed right after Enter is not lost (`keepTypedKey`; a plain
  /// text box would turn «34554325» into «4554325»). The row keeps the wire
  /// value (`"1500.00"`, a quantity `"10.000"`); [after] does what else the
  /// value changes. In the semantics tree the box is
  /// `table:<tab>/<row>/field:<field>` (the editor sets it itself).
  Widget _rowText(
    String path,
    JsonMap row,
    String field,
    String label,
    double width, {
    bool amount = false,
    String? hint,
    ValueChanged<Object?>? after,
  }) {
    final key = '$path.${row['uid']}.$field';
    return _cell(
      field,
      width,
      FieldEditor(
        key: Key('setup-$key'),
        meta: FieldMeta(
          name: field,
          label: label,
          kind: !amount
              ? FieldKind.string
              : (field == 'qty' ? FieldKind.qty : FieldKind.amount),
          hint: hint,
        ),
        value: row[field],
        errorText: _fieldErrors[key],
        onChanged: (v, _, {required commit}) {
          row[field] = v;
          after?.call(v);
          // `row` is the stored map: no copy needed.
          _changed(key);
        },
      ),
      identified: false,
    );
  }

  /// A cell of a row, keyed by its [field]: a cell that appears or disappears
  /// with a choice in the row («Банківський рахунок» after «Вид», «Сума у
  /// валюті» after a foreign account) does not take the place (and with it the
  /// focus and the typed text) of the cell after it, so «850000» typed after
  /// choosing the account is not lost with the box it went into. In the
  /// semantics tree the cell is `table:<tab>/<row>/field:<field>`
  /// (`DsRowField`); [identified] is `false` for a `FieldEditor`, which sets
  /// that identifier itself.
  Widget _cell(
    String field,
    double width,
    Widget child, {
    bool identified = true,
  }) => KeyedSubtree(
    key: ValueKey('cell.$field'),
    child: SizedBox(
      width: width,
      child: identified ? DsRowField(field: field, child: child) : child,
    ),
  );

  /// A date of a row (`YYYY-MM-DD`): typed as in any date field (`01032024`,
  /// `1.3.24`, `+`, `т`, F4 for the calendar) and shown as `01.03.2024` once
  /// left, so «01032024» does not stay as typed. A date typed as text in an
  /// older draft is read the same way.
  Widget _rowDate(
    String path,
    JsonMap row,
    String field,
    String label,
    double width,
  ) {
    final key = '$path.${row['uid']}.$field';
    final raw = row[field]?.toString() ?? '';
    return _cell(
      field,
      width,
      FieldEditor(
        key: Key('setup-$key'),
        meta: FieldMeta(name: field, label: label, kind: FieldKind.date),
        value: raw.isEmpty ? null : (Fmt.parseDateInput(raw) ?? raw),
        errorText: _fieldErrors[key],
        onChanged: (v, _, {required commit}) {
          row[field] = v;
          _changed(key);
        },
      ),
      identified: false,
    );
  }

  /// «Валюта» of a customer or supplier row and, once a currency is given,
  /// «Сума у валюті»: a nonresident's debt goes to 362 / 632 with the amount in
  /// the currency. The hryvnia amount is the debt at the NBU rate of the
  /// balances date. «Країна» is in every row: a party from another country is a
  /// nonresident, whose debt goes to 362 / 632 also in hryvnias. Both are
  /// chosen from their catalogs ([_rowCode]): an empty one looks empty and
  /// means the hryvnia or Ukraine (a grey «USD» or «US» would read as chosen).
  /// «Борг у валюті» keeps its place in a row without a currency ([_gap]), so
  /// the columns of the rows stay aligned.
  List<Widget> _currencyCells(String path, JsonMap r) => [
    _rowCode(path, r, 'currency', 'Валюта', 170, 'currency'),
    if (settlementCurrency(r) != null)
      _rowText(
        path,
        r,
        'amountCur',
        'Заборгованість у валюті',
        150,
        amount: true,
      )
    else
      _gap('amountCur', 150),
    // A nonresident's country: the card gets it, so 9-ЗЕЗ and the English forms
    // need no second visit to the card.
    _rowCode(path, r, 'country', 'Країна', 200, 'country'),
  ];

  /// The place of the cell [field] in a row that has no such cell now (the
  /// currency amount of a hryvnia row): an empty box as wide as the cell, not a
  /// stop for Enter or Tab. Every row wraps at the same cells, so the columns
  /// of the rows stay aligned as in a table part.
  Widget _gap(String field, double width) => KeyedSubtree(
    key: ValueKey('gap.$field'),
    child: SizedBox(width: width, height: DsSize.fieldLabel + DsSize.control),
  );

  /// A catalog code in a row (`currency` «USD», `country` «US»), chosen like
  /// every reference in the wizard: typing shows the matches of the server's
  /// search (by the code, the name or a country's numeric code «840»), and F4
  /// opens the full choice. The row keeps the code, as `org.create` takes it;
  /// the field shows the item by its catalog's presentation («US Сполучені
  /// Штати Америки»). An empty field is empty, with no sample inside. A catalog
  /// the server's model does not have gets a plain text field.
  Widget _rowCode(
    String path,
    JsonMap r,
    String field,
    String label,
    double width,
    String catalog,
  ) {
    final types =
        ref.watch(catalogTypesProvider).value ?? const <CatalogTypeMeta>[];
    final type = types.where((t) => t.code == catalog).firstOrNull;
    if (type == null) return _rowText(path, r, field, label, width);
    _askCodes(catalog);
    final key = '$path.${r['uid']}.$field';
    final code = r[field]?.toString().trim() ?? '';
    final item = _codeItems[catalog]?[code.toUpperCase()];
    return _cell(
      field,
      width,
      FieldEditor(
        key: Key('setup-$key'),
        meta: FieldMeta(
          name: field,
          label: label,
          kind: FieldKind.ref,
          refType: catalog,
        ),
        // An item not known yet (the list is still loading): its code.
        value: code.isEmpty ? null : (item?.id ?? code),
        repr: code.isEmpty
            ? null
            : (item?.presentedBy(type.presentation) ?? code),
        errorText: _fieldErrors[key],
        onChanged: (v, repr, {required commit}) {
          final hadCurrency = settlementCurrency(r) != null;
          final id = v?.toString() ?? '';
          if (id.isEmpty) {
            r.remove(field);
          } else {
            r[field] = _codeOf(catalog, id) ?? id;
            if (_codeOf(catalog, id) == null) {
              unawaited(_resolveCode(catalog, id, r, field, key));
            }
          }
          _changed(key);
          // «Борг у валюті» appears with the currency and is the next field for
          // Enter.
          if (field == 'currency' &&
              !hadCurrency &&
              settlementCurrency(r) != null) {
            _focusRowFieldAfterBuild('$path.${r['uid']}.amountCur');
          }
        },
      ),
      identified: false,
    );
  }

  /// The code of item [id] of [catalog] among the items read ([_askCodes]);
  /// `null` if not read.
  String? _codeOf(String catalog, String id) =>
      _codeItems[catalog]?.values.where((i) => i.id == id).firstOrNull?.code;

  /// Reads the items of [catalog] once (the countries, the currencies: a few
  /// hundred), so a code of the draft is shown by its item and a chosen item
  /// goes into the draft as its code.
  void _askCodes(String catalog) {
    if (!_codesAsked.add(catalog)) return;
    unawaited(() async {
      try {
        final page = await ref
            .read(apiProvider)
            .catalogList(type: catalog, limit: 1000);
        if (!mounted) return;
        _rebuild(
          () => _codeItems[catalog] = {
            for (final i in page.items)
              if (i.code.isNotEmpty) i.code.toUpperCase(): i,
          },
        );
      } on Object {
        // The codes stay as typed; the server checks them on «Створити».
        _codesAsked.remove(catalog);
      }
    }());
  }

  /// The code of item [id] chosen in a row before its catalog was read
  /// ([_askCodes]): asked of the server, then put into the row.
  Future<void> _resolveCode(
    String catalog,
    String id,
    JsonMap r,
    String field,
    String key,
  ) async {
    try {
      final item = await ref.read(apiProvider).catalogGet(catalog, id);
      if (!mounted || r[field] != id || item.code.isEmpty) return;
      r[field] = item.code;
      _codeItems.putIfAbsent(catalog, () => {})[item.code.toUpperCase()] = item;
      _changed(key);
    } on Object {
      // The server names a wrong code on «Створити».
    }
  }

  Widget _rowChoice(
    JsonMap row,
    String field,
    String label,
    List<(String, String)> options,
    double width, {
    ValueChanged<String?>? after,
  }) => _cell(
    field,
    width,
    DsDropdownField<String>(
      key: Key('setup-row.${row['uid']}.$field'),
      // A value not among the options (a free-text tax of an older draft) shows
      // as not chosen, and the balances check asks to choose one.
      value: switch (row[field]?.toString()) {
        null => options.firstOrNull?.$1,
        final v => options.any((o) => o.$1 == v) ? v : null,
      },
      label: label,
      items: [
        for (final (v, l) in options)
          DropdownMenuItem(
            value: v,
            child: Text(l, overflow: TextOverflow.ellipsis),
          ),
      ],
      onChanged: (v) {
        row[field] = v;
        after?.call(v);
        _changed();
      },
    ),
  );

  /// The bank account of a money balance: a row of the «Реквізити» table
  /// «Банківські рахунки», picked rather than typed again.
  Widget _bankChoice(JsonMap row) {
    final banks = bankRows(d);
    final key = 'balances.cash.${row['uid']}.account';
    final value = bankRowOf(d, row['account'])?['uid']?.toString();
    return _cell(
      'account',
      420,
      DsDropdownField<String>(
        key: Key('setup-$key'),
        value: value,
        label: 'Банківський рахунок',
        disabledHint:
            'Додайте рахунок у таблицю «Банківські рахунки» кроку '
            '«Реквізити»',
        errorText: _fieldErrors[key],
        items: [
          for (final b in banks)
            DropdownMenuItem(
              value: '${b['uid']}',
              child: Text(bankRowLabel(b), overflow: TextOverflow.ellipsis),
            ),
        ],
        onChanged: banks.isEmpty
            ? null
            : (v) {
                row['account'] = v;
                _changed(key);
              },
      ),
    );
  }

  /// A yes/no box in a row; [width] keeps its label on one line (otherwise
  /// «Вхідну ПН зареєстровано» would wrap onto the next row).
  Widget _rowCheck(
    JsonMap row,
    String field,
    String label, {
    double width = 260,
    ValueChanged<bool>? after,
  }) => _cell(
    field,
    width,
    DsCheckboxField(
      besideFields: true,
      label: label,
      value: row[field] == true,
      onChanged: (v) {
        row[field] = v;
        after?.call(v);
        _changed();
      },
    ),
  );

  /// A row cell drawn from the server's model: the catalog field [meta] (its
  /// label, kind, checks and hint: `counterparty.ipn`,
  /// `counterparty.vatPayer`), edited with the form editor. The value is the
  /// row's `[meta.name]`; a server error for it is shown under it.
  Widget _rowField(String path, JsonMap row, FieldMeta meta, double width) {
    final key = '$path.${row['uid']}.${meta.name}';
    return _cell(
      meta.name,
      width,
      FieldEditor(
        key: Key('setup-$key'),
        // The server creates the card, so no requisite is required to create
        // the row, whatever the card requires later.
        meta: meta.copyWith(required: false),
        value: row[meta.name],
        errorText: _fieldErrors[key],
        onChanged: (v, _, {required commit}) {
          row[meta.name] = v;
          _changed(key);
        },
      ),
      identified: false,
    );
  }

  Widget _rowsEditor(
    BalanceTab tab,
    List<Widget> Function(JsonMap row) cells,
    JsonMap Function() init, {
    String? note,
    List<Widget> header = const [],
    Widget? Function(JsonMap row, int index)? below,
  }) {
    final path = 'balances.${tab.name}';
    final rows = d.rows(path);
    return ListView(
      padding: const EdgeInsets.only(top: 12),
      children: [
        ...header,
        if (note != null)
          Padding(
            padding: const EdgeInsets.only(bottom: 10),
            child: Text(note, style: Theme.of(context).textTheme.bodySmall),
          ),
        // Enter goes from the last field of a row to the next row, Del on a
        // row deletes it after a question, Ins adds one.
        KeyedSubtree(
          key: Key('setup-rows-${tab.name}'),
          child: DsFieldRows(
            key: _rowsKeys.putIfAbsent(
              tab,
              () => GlobalKey(debugLabel: 'setup-rows-${tab.name}'),
            ),
            // `table:<tab>/<row>/field:<field>` of the semantics tree
            name: tab.name,
            rowCount: rows.length,
            rowKey: (i) => '${rows[i]['uid']}',
            cells: (_, i) => cells(rows[i]),
            below: below == null ? null : (_, i) => below(rows[i], i),
            onRemove: (i) => _removeRow(path, rows[i]),
            onAdd: () => _addRow(path, init()),
            addKey: Key('setup-add-${tab.name}'),
          ),
        ),
      ],
    );
  }
}
