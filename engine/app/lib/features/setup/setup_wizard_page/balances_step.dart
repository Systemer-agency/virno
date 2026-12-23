part of 'setup_wizard_page.dart';

/// The drafts whose «Капітал і інше» has already offered the row of 471: a row
/// the user deleted is not offered again while the wizard is open.
final _optionRowsOffered = Expando<Set<String>>('option rows offered');

/// Step «Залишки».
extension _BalancesStep on _SetupWizardPageState {
  /// The tabs of the draft: the core ones it asks and the ones of the module
  /// parts it asks ([SetupBalanceTab.shown]), in their order.
  List<BalanceTab> get _balanceTabs => byOrder([
    for (final t in [
      BalanceTab.cash,
      BalanceTab.customers,
      BalanceTab.suppliers,
      if (d.flag('profile.hasInventory')) BalanceTab.stock,
      BalanceTab.taxes,
      if (!d.isFop) BalanceTab.equity,
      if (asksPreStart(d)) BalanceTab.preStart,
      // Shown by the flag, for any kind of person (a ФОП keeps «ОЗ і НМА» too).
      if (d.flag('profile.hasFixedAssets')) BalanceTab.assets,
    ])
      (t.order, t),
    for (final t in d.parts.tabs)
      if (t.shown(d)) (t.tab.order, t.tab),
  ]);

  /// The check of the 00 balance is shown unless the server's preview for the
  /// kind of the draft says the rule of the profile closes the difference
  /// ([SetupResult.balanceClosedTo]: a ФОП keeps no balance sheet, so the
  /// difference goes to 401). Before the first response, and while the first
  /// one is a rejection, the check stays with its «рахується…» / «не
  /// пораховано».
  bool get _balanceControlShown => switch (_balanceRule) {
    (:final kind, :final closedTo) when kind == d.kind => closedTo == null,
    _ => true,
  };

  /// A row on «Капітал і інше» for each account of a switched-on policy option
  /// (471 of the vacation reserve), unless the tab has one: a switched-on
  /// option needs its opening balance.
  void _offerOptionRows(List<SetupOpeningAccount> offered) {
    const path = 'balances.equity';
    final rows = d.rows(path);
    var added = false;
    for (final a in offered) {
      if (a.policyOption == null) continue;
      final seen = _optionRowsOffered[d.data] ??= <String>{};
      if (!seen.add(a.account)) continue;
      if (rows.any((r) => r['account'] == a.account)) continue;
      rows.add({'uid': '${++_uid}', 'account': a.account, 'side': a.side.wire});
      added = true;
    }
    if (added) d.setRows(path, rows);
  }

  Widget _balanceTab(BalanceTab tab) {
    const p = 'balances';
    if (d.parts.tab(tab) case final part?) return part.build(_partContext);
    switch (tab) {
      case BalanceTab.cash:
        return _rowsEditor(
          tab,
          (r) {
            final isBank =
                CashBalanceKind.parse(r['kind']) == CashBalanceKind.bank;
            final bank = isBank ? bankRowOf(d, r['account']) : null;
            return [
              _rowChoice(
                r,
                'kind',
                'Вид',
                [
                  (CashBalanceKind.cash.wire, 'Каса (301)'),
                  (
                    CashBalanceKind.bank.wire,
                    'Банківський рахунок (311 / 312)',
                  ),
                ],
                260,
                after: (v) {
                  // The only bank account is the one meant.
                  final banks = bankRows(d);
                  if (CashBalanceKind.parse(v) == CashBalanceKind.bank &&
                      r['account'] == null &&
                      banks.length == 1) {
                    r['account'] = banks.first['uid'];
                  }
                },
              ),
              if (isBank) _bankChoice(r),
              if (bank != null && bankForeign(bank))
                _rowText(
                  '$p.cash',
                  r,
                  'amountCur',
                  'Сума у валюті ${bankCurrencyCode(bank)}',
                  170,
                  amount: true,
                ),
              _rowText('$p.cash', r, 'amount', 'Сума, грн', 150, amount: true),
            ];
          },
          () => {'kind': CashBalanceKind.cash.wire},
          // Without a limit, every closing would warn «ліміт каси не
          // встановлено» for each day of the month.
          header: [
            if (!d.isFop) ...[
              _fields([
                _amountText(cashDeskLimitPath, 'Ліміт каси, грн', width: 220),
              ]),
              _note(
                'Ліміт залишку готівки в касі встановлює підприємство '
                'розпорядчим документом (п. 14–15 розд. II Положення НБУ '
                '№ 148). Він потрапить у картку «Основна каса»; змінити — '
                'Банк і каса → Каси.',
              ),
              const SizedBox(height: 8),
            ],
          ],
          note:
              'Залишок на банківському рахунку вибирається з таблиці «Банківські '
              'рахунки» кроку «Реквізити»: IBAN вводиться один раз. Валютний '
              'рахунок — 312, сума в гривні — за курсом НБУ на дату залишків, '
              'якщо її не вказано.',
          below: (r, i) =>
              _rateNote('cash', 'amount', r, i, cashRowCurrency(d, r)),
        );
      case BalanceTab.customers:
        return _rowsEditor(
          tab,
          (r) => [
            _rowText('$p.customers', r, 'counterparty', 'Покупець', 240),
            _rowText('$p.customers', r, 'edrpou', 'ЄДРПОУ / РНОКПП', 150),
            ..._partyKindCell('$p.customers', r),
            ..._partyVatCells('$p.customers', r),
            ..._currencyCells('$p.customers', r),
            _rowText(
              '$p.customers',
              r,
              'debt',
              'Заборгованість покупця (з ПДВ)',
              170,
              amount: true,
            ),
            _rowText(
              '$p.customers',
              r,
              'advance',
              'Аванс отриманий',
              150,
              amount: true,
            ),
            if (d.vatPayer) ...[
              _vatRegimeChoice(r),
              // A typed amount, 0 too, is sent as typed; an empty one is the
              // server's (shown in the hint, `setup.preview`).
              _rowText(
                '$p.customers',
                r,
                'advanceVat',
                'ПДВ з авансу (643)',
                150,
                amount: true,
                hint: _derivedHint('customers', r, 'advanceVat'),
              ),
            ],
          ],
          () => {},
          below: (r, i) =>
              _rateNote('customers', 'debt', r, i, settlementCurrency(r)),
        );
      case BalanceTab.suppliers:
        return _rowsEditor(
          tab,
          (r) => [
            _rowText('$p.suppliers', r, 'counterparty', 'Постачальник', 240),
            _rowText('$p.suppliers', r, 'edrpou', 'ЄДРПОУ / РНОКПП', 150),
            ..._partyKindCell('$p.suppliers', r),
            ..._partyVatCells('$p.suppliers', r),
            ..._currencyCells('$p.suppliers', r),
            _rowText(
              '$p.suppliers',
              r,
              'debt',
              'Заборгованість постачальнику',
              170,
              amount: true,
            ),
            _rowText(
              '$p.suppliers',
              r,
              'advance',
              'Аванс виданий',
              150,
              amount: true,
            ),
            if (d.vatPayer) ...[
              _vatRegimeChoice(r),
              // The mark records that «the tax invoice of the advance is
              // registered» (ПКУ п. 198.6); the server computes the credit from
              // it and posts Дт 00 Кт 644, and the hint of the field below
              // shows that amount (`setup.preview`).
              _rowCheck(
                r,
                'vatRegistered',
                'Вхідну ПН зареєстровано',
                after: (on) {
                  // No invoice, no credit: an amount left here would be a
                  // contradiction that the server rejects.
                  if (!on) r.remove('advanceVat');
                },
              ),
              if (r['vatRegistered'] == true)
                _rowText(
                  '$p.suppliers',
                  r,
                  'advanceVat',
                  'ПК з авансу (644)',
                  150,
                  amount: true,
                  hint: _derivedHint('suppliers', r, 'advanceVat'),
                )
              else
                _gap('advanceVat', 150),
            ],
          ],
          () => {},
          below: (r, i) =>
              _rateNote('suppliers', 'debt', r, i, settlementCurrency(r)),
        );
      case BalanceTab.stock:
        return _rowsEditor(
          tab,
          (r) => [
            _rowText('$p.stock', r, 'item', 'Номенклатура', 240),
            // The kind of the item as the server's card describes it: by the
            // server's rule the row's account is the account of that kind
            // (materials 201, products 26, goods 281…), not a choice in the
            // wizard.
            ..._itemKindCell('$p.stock', r),
            _rowText(
              '$p.stock',
              r,
              'warehouse',
              'Склад',
              200,
              hint: 'Порожньо — основний склад',
            ),
            _rowChoice(r, 'unit', 'Од.', stockUnits, 90),
            _rowText('$p.stock', r, 'qty', 'Кількість', 120, amount: true),
            _rowText('$p.stock', r, 'amount', 'Сума, грн', 150, amount: true),
          ],
          () => {'unit': 'pcs'},
          note:
              'Рахунок рядка — за видом номенклатури: сировина й матеріали — '
              '201, готова продукція — 26, МШП — 22, товари — 281. Склад, '
              'якого ще немає, буде створено за назвою.',
        );
      case BalanceTab.taxes:
        final taxes = wizardTaxOptions(d);
        final tables = d.balanceTables;
        return _rowsEditor(
          tab,
          (r) => [
            _rowChoice(r, 'tax', 'Податок', [
              for (final t in taxes)
                (
                  t.code,
                  switch (tables?.taxAccount(t.code)) {
                    final account? => '${t.name} ($account)',
                    null => t.name,
                  },
                ),
            ], 340),
            _rowChoice(r, 'side', 'Стан', [
              (DraftTaxSide.debt.wire, 'Заборгованість перед бюджетом'),
              (DraftTaxSide.overpaid.wire, 'Переплата'),
            ], 200),
            _rowText('$p.taxes', r, 'amount', 'Сума', 150, amount: true),
          ],
          () => {'tax': taxes.first.code, 'side': DraftTaxSide.debt.wire},
          note:
              'Сальдо 641, 642, 651 ведеться за видами податків (аналітика '
              '«Податок»): сплата податку після початку обліку закриє саме '
              'цей залишок.',
        );
      case BalanceTab.equity:
        final tables = d.balanceTables;
        final offered = tables?.equityOffered(d) ?? const [];
        _offerOptionRows(offered);
        final reserve = offered.any((a) => a.fields.isNotEmpty);
        return _rowsEditor(
          tab,
          (r) => [
            _rowChoice(r, 'account', 'Рахунок', [
              for (final a in offered) (a.account, a.label),
            ], 320),
            _rowChoice(r, 'side', 'Сальдо', [
              (SetupBalanceSide.credit.wire, 'Кредит (капітал, прибуток)'),
              (
                SetupBalanceSide.debit.wire,
                'Дебет (збиток, неоплачений капітал)',
              ),
            ], 280),
            _rowText('$p.equity', r, 'amount', 'Сума', 150, amount: true),
            // 471: the part of the ESV from the inventory act of the previous
            // program; the server enters the two parts by it (НП(С)БО 11
            // п. 13). Blank is not 0.
            ...switch (tables?.equityAccount(r['account'])?.fields) {
              final fields? when fields.isNotEmpty => [
                for (final f in fields)
                  _rowText('$p.equity', r, f.key, f.label, 150, amount: true),
              ],
              _ => [_gap('esv', 150)],
            },
          ],
          () => {
            'account': ?tables?.newEquityRow.account,
            'side': (tables?.newEquityRow.side ?? SetupBalanceSide.credit).wire,
          },
          // The tab takes only class 4 accounts, so the help says where the
          // rest goes (372 and 685 are looked for here) and, with 471, what «у
          // т. ч. ЄСВ» is (an empty field stays empty, with no sample in it).
          note:
              'Рахунки власного капіталу (клас 4). Залишки на інших рахунках '
              'без окремої вкладки (372, 377, 685, 644 тощо) введіть після '
              'створення в документі «Введення залишків», вкладка «Залишки на '
              'рахунках», — з тією самою датою залишків.'
              '${reserve ? ' Для 471 «у т. ч. ЄСВ» — ЄСВ, нарахований на '
                        'забезпечення, з акта інвентаризації попередньої '
                        'програми (немає — 0): оплату відпусток і ЄСВ буде '
                        'введено окремими рядками.' : ''}',
        );
      case BalanceTab.preStart:
        return _rowsEditor(
          tab,
          (r) => [
            // An account of the chart, as in the document: typing searches it,
            // F4 opens the chart; the row keeps the code.
            _rowField(
              '$p.preStart',
              r,
              const FieldMeta(
                name: 'account',
                label: 'Рахунок',
                kind: FieldKind.account,
                hint: 'Класи 7–9, крім 79',
              ),
              150,
            ),
            _rowChoice(r, 'side', 'Оборот', [
              (SetupBalanceSide.credit.wire, 'Кредит (доходи)'),
              (SetupBalanceSide.debit.wire, 'Дебет (витрати)'),
            ], 220),
            _rowText('$p.preStart', r, 'amount', 'Сума', 170, amount: true),
          ],
          () => {'side': SetupBalanceSide.credit.wire},
          note:
              'Обороти рахунків доходів і витрат з 1 січня до дати залишків '
              '${Fmt.date(d.balancesDate)} без закриття на 79: звіт про '
              'фінансові результати й декларація з податку на прибуток за рік '
              'беруть їх разом з місяцями в програмі. Результат цих місяців '
              '(доходи мінус витрати) уже є у вступному сальдо 79 на вкладці '
              '«Капітал і інше» — вони мають збігатися. Майстер створить '
              'документ «Обороти до початку обліку» (розділ «Головне»): '
              'проводок він не має, рух коштів і зміни капіталу з 1 січня '
              'для звітів про рух грошових коштів і про власний капітал '
              'вносять на його вкладках. Якщо підприємство зареєстроване '
              'цього року й до початку обліку не працювало, вкладку лишіть '
              'порожньою.',
        );
      case BalanceTab.assets:
        return ListView(
          padding: const EdgeInsets.only(top: 12),
          children: [
            Text(
              'Основні засоби й НМА вводяться документом «$assetOpeningDocument» '
              '(розділ «ОЗ і НМА») після створення організації: первісна '
              'вартість, накопичений знос, строк використання, метод '
              'амортизації, податкова група. Проводки: Дт 10x Кт 00 і Дт 00 '
              'Кт 131. Документ відкривається з датою залишків '
              '${Fmt.date(d.balancesDate)}.'
              '${_balanceControlShown ? ' Поки їх не введено, контроль сальдо рахунку 00 унизу показує різницю на їхню залишкову вартість (кредитові залишки більші): якщо капітал (40, 44) пораховано разом з ними, створіть підприємство «як є».' : ''}',
            ),
            if (d.flag('start.setLockDate'))
              _note(
                'Документ датується ${Fmt.date(d.balancesDate)}. Дату '
                'заборони змін майстер встановить на цю ж дату, тож перед '
                'введенням ОЗ її доведеться зняти. Щоб не знімати, '
                'поверніться до кроку «Початок обліку» і зніміть позначку '
                '«Встановити дату заборони змін», а після введення ОЗ '
                'встановіть її в меню ⋮ → «Налаштування» → «Період і '
                'облікова політика»'
                '${AppCommands.byInput(context, keys: ' (${AppCommands.hint(AppCommands.palette)} «Дата заборони змін»)', touch: '')}.',
              ),
          ],
        );
      case _:
        // A part tab that no part provides: nothing is shown.
        return const SizedBox.shrink();
    }
  }

  /// «ПДВ» of a customer or supplier row: the VAT of its supplies. The server
  /// takes from it the VAT of the debt and of the advance that was not entered,
  /// and creates the contract by it: «З ПДВ» is 20/120, «Звільнено від ПДВ» and
  /// «Без ПДВ» are 0.
  Widget _vatRegimeChoice(JsonMap r) => _rowChoice(r, 'vatRegime', 'ПДВ', [
    for (final v in SetupVatRegime.values) (v.wire, v.label),
  ], 190);

  /// «Вид» of a new item of a row of «Запаси»: the field `kind` of the
  /// catalog `item` as the server's model describes it.
  List<Widget> _itemKindCell(String path, JsonMap r) {
    final meta =
        (ref.watch(catalogTypesProvider).value ?? const <CatalogTypeMeta>[])
            .where((t) => t.code == 'item')
            .firstOrNull
            ?.fields
            .where((f) => f.name == 'kind')
            .firstOrNull;
    return [if (meta != null) _rowField(path, r, meta, 220)];
  }

  /// The value `setup.preview` computed for the blank [field] of row [r] in tab
  /// [table] (`derived`): the row's place in the request is its place in the
  /// table.
  SetupDerived? _derived(String table, JsonMap r, String field) {
    final i = d.rows('balances.$table').indexWhere((x) => x['uid'] == r['uid']);
    return i < 0
        ? null
        : _freshPreview?.derivedAt('draft.balances.$table[$i].$field');
  }

  /// The hint of a blank field: the value the server computed for it.
  String? _derivedHint(String table, JsonMap r, String field) =>
      switch (_derived(table, r, field)) {
        null => null,
        final v => '${Fmt.amount(v.value)} — ${v.note}',
      };

  /// Under a row with an amount in currency [currency] and no hryvnias: the
  /// hryvnias the server computed at the NBU rate of the balances date
  /// (`setup.preview` `derived`); without the rate, the server's rejection
  /// under the row and «Встановити курс НБУ…» right there.
  Widget? _rateNote(
    String table,
    String field,
    JsonMap r,
    int index,
    String? currency,
  ) {
    final date = d.balancesDate;
    if (currency == null || date == null) return null;
    final path = 'draft.balances.$table[$index].$field';
    if (_freshPreview?.derivedAt(path) case final v?) {
      return Text(
        key: Key('setup-$table-rate-$index'),
        'Сума в гривні ${v.note}: ${Fmt.amount(v.value)} грн',
        style: Theme.of(context).textTheme.bodySmall,
      );
    }
    final refusal = switch (_previewFresh ? _previewRefusal : null) {
      null => null,
      final e => ValidationErrors.of(
        e,
      ).all.where((m) => m.fieldPath == path).firstOrNull,
    };
    if (refusal == null) return null;
    return NoticeBanner(
      key: Key('setup-$table-no-rate-$index'),
      tone: StatusTone.warning,
      dense: true,
      text:
          '${refusal.message}: суму в гривні не пораховано. Вкажіть суму в '
          'гривні або встановіть курс НБУ $currency на ${Fmt.date(date)}.',
      actions: [
        TextButton(
          key: Key('setup-$table-set-rate-$index'),
          onPressed: () => unawaited(_setNbuRate(currency, date)),
          child: const Text('Встановити курс НБУ…'),
        ),
      ],
    );
  }

  /// «Встановити курс НБУ…»: saves the rate of [currency] on [date] to the
  /// register of rates (`rates.set`, the same as Налаштування → Курси валют),
  /// then the server computes the row at it (`setup.preview`).
  Future<void> _setNbuRate(String currency, String date) async {
    final api = _api;
    final saved = await showFormDialog<String>(
      context,
      id: 'setup-nbu-rate',
      title: 'Курс НБУ $currency на ${Fmt.date(date)}',
      fields: [
        FieldMeta(
          name: 'rate',
          label: 'Курс, грн за 1 $currency',
          kind: FieldKind.rate,
          required: true,
          hint:
              'Офіційний курс НБУ на дату залишків (НП(С)БО 21 п. 5); '
              'запишеться в «Курси валют»',
        ),
      ],
      save: (v) async {
        final rate = '${v['rate'] ?? ''}'.trim();
        await api.setNbuRate(currency, date, rate);
        return rate;
      },
    );
    if (saved == null || !mounted) return;
    _previewOf = null;
    _askPreview(now: true);
  }

  /// «Вид» of a customer or supplier: the field `kind` of the `counterparty`
  /// catalog as the server's model describes it, not required here. If left
  /// blank, the server picks the kind of the card it creates by the code and
  /// the side (a buyer with a РНОКПП is an individual, a supplier with one a
  /// ФОП, a party from another country a nonresident); if chosen, the card has
  /// that kind.
  List<Widget> _partyKindCell(String path, JsonMap r) {
    final meta =
        (ref.watch(catalogTypesProvider).value ?? const <CatalogTypeMeta>[])
            .where((t) => t.code == 'counterparty')
            .firstOrNull
            ?.fields
            .where((f) => f.name == 'kind')
            .firstOrNull;
    return [if (meta != null) _rowField(path, r, meta, 190)];
  }

  /// «ІПН платника ПДВ» and «Платник ПДВ» of a customer or supplier: the fields
  /// of the `counterparty` catalog as the server's model describes them (label,
  /// kind, checks); the card the server creates takes them. Asked of a VAT
  /// payer: the party's status decides the VAT in its debt and in the documents
  /// after the start.
  List<Widget> _partyVatCells(String path, JsonMap r) {
    if (!d.vatPayer) return const [];
    final fields =
        (ref.watch(catalogTypesProvider).value ?? const <CatalogTypeMeta>[])
            .where((t) => t.code == 'counterparty')
            .firstOrNull
            ?.fields ??
        const <FieldMeta>[];
    return [
      for (final (name, width) in const [('ipn', 150.0), ('vatPayer', 160.0)])
        if (fields.where((f) => f.name == name).firstOrNull case final meta?)
          _rowField(path, r, meta, width),
    ];
  }

  Widget _balancesStep() {
    final tabs = _balanceTabs;
    final theme = Theme.of(context);
    return AppTabController(
      length: tabs.length,
      child: Builder(
        builder: (context) {
          // Ins on the step adds a row to this tab (`_onPanelKey`).
          _balanceTabsController = AppTabController.of(context);
          // «Додати рядок» of each tab is the target of Ins (`addRow`)
          return ActionTarget(
            ids: const {'addRow'},
            child: LayoutBuilder(
              builder: (context, box) {
                // A phone, or a window too low for the tables (the tables at
                // their least height, the tabs, the date line and the balance
                // of 00 do not fit): the step scrolls as one, with the tables
                // at their least height and a strip of the step left in sight
                // to scroll it by.
                if (FormBody.flowsIn(context) ||
                    box.maxHeight <
                        _SetupWizardPageState._tablesMinHeight +
                            DsSize.tab +
                            2 * DsSize.control) {
                  return SingleChildScrollView(
                    key: const Key('setup-balances-scroll'),
                    child: _balancesColumn(
                      tabs,
                      theme,
                      tablesHeight: math.min(
                        _SetupWizardPageState._tablesMinHeight,
                        math.max(0.0, box.maxHeight - FormBody.flowGrip),
                      ),
                    ),
                  );
                }
                return _balancesColumn(tabs, theme);
              },
            ),
          );
        },
      ),
    );
  }

  /// [tablesHeight] is the height of the tables in the single scroll of a low
  /// window; `null` means they take the rest of the step.
  Widget _balancesColumn(
    List<BalanceTab> tabs,
    ThemeData theme, {
    double? tablesHeight,
  }) {
    final view = AppTabView(children: [for (final t in tabs) _balanceTab(t)]);
    // The check of 00 is the balance of the documents the server would post
    // (`setup.preview`): «Дт 00» is the credit balances of the accounts, «Кт
    // 00» the debit ones.
    final preview = _freshPreview;
    final b = preview?.balance;
    final rowChecks = balanceRowChecks(d);
    // The server's rejection; the errors of the client's checks are those of
    // the step («Далі»).
    final errors = _previewErrorLines;
    final balanceLines = preview == null
        ? const <String>[]
        : _balanceWarnings(preview);
    final balanced = b == null || b.balanced;
    final state = errors.isNotEmpty
        ? (_previewFailure != null
              ? 'не пораховано'
              : 'не пораховано: виправте рядки, названі нижче')
        : preview == null
        ? 'рахується…'
        : balanced
        ? 'збалансовано'
        : balanceLines.firstOrNull ?? 'не збалансовано';
    // The figures of the current draft only: «—» while the server is computing
    // it, or if it rejected it or failed.
    String figure(String? amount) =>
        preview == null ? '—' : Fmt.amount(amount ?? '0');
    final warnings = [
      if (preview != null)
        for (final w in preview.warnings)
          if (w.field.startsWith('draft.balances') &&
              w.message != balanceLines.firstOrNull)
            w.line,
      ...rowChecks.warnings,
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: tablesHeight == null ? MainAxisSize.max : MainAxisSize.min,
      children: [
        Text(
          'Залишки на ${Fmt.date(d.balancesDate)} (документ «Введення '
          'залишків», допоміжний рахунок 00).',
        ),
        // The lines of the part tabs (where the balances from BAS / 1С go).
        for (final t in d.parts.tabs)
          if (t.header case final header? when tabs.contains(t.tab))
            header(_partContext),
        AppTabBar(
          tabs: [
            for (final t in tabs)
              AppTab(t.label, key: Key('setup-balances-${t.name}')),
          ],
        ),
        if (tablesHeight == null)
          Expanded(child: view)
        else
          SizedBox(height: tablesHeight, child: view),
        const Divider(),
        // The check of the opening balances: `status:setup-balance` with its
        // three figures, each read by its own address.
        if (_balanceControlShown)
          figureGroup(
            'setup-balance',
            DefaultTextStyle.merge(
              key: const Key('setup-balance-control'),
              style: TextStyle(
                color: preview == null && errors.isEmpty
                    ? theme.colorScheme.onSurfaceVariant
                    : balanced && errors.isEmpty
                    ? theme.colorScheme.primary
                    : theme.colorScheme.error,
                fontWeight: DsFontWeight.strong,
              ),
              child: Wrap(
                children: [
                  withSemanticsId(
                    'status:setup-balance.debit',
                    Text('Дт 00: ${figure(b?.cr)}'),
                  ),
                  const Text(' · '),
                  withSemanticsId(
                    'status:setup-balance.credit',
                    Text('Кт 00: ${figure(b?.dr)}'),
                  ),
                  const Text(' · '),
                  withSemanticsId('status:setup-balance.state', Text(state)),
                ],
              ),
            ),
          ),
        if (errors.isNotEmpty)
          withSemanticsId(
            'status:setup-balance-errors',
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final e in errors)
                  Text(e, style: TextStyle(color: theme.colorScheme.error)),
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
          ),
        if (warnings.isNotEmpty)
          withSemanticsId(
            'status:setup-balance-warnings',
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final w in warnings)
                  Text(
                    '⚠ $w',
                    style: TextStyle(color: theme.colorScheme.tertiary),
                  ),
              ],
            ),
          ),
      ],
    );
  }
}
