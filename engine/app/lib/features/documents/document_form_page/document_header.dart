part of 'document_form_page.dart';

/// «Внутрішній №», «Дата», «Коментар» of an older server without
/// `standardFields`.
const _numberField = FieldMeta(
  name: 'number',
  label: DocNumber.label,
  kind: FieldKind.string,
  semantic: FieldSemantic.code,
  role: FieldRole.number,
);
const _dateField = FieldMeta(
  name: 'date',
  label: 'Дата',
  kind: FieldKind.date,
  required: true,
);
const _commentField = FieldMeta(
  name: 'comment',
  label: 'Коментар',
  kind: FieldKind.string,
);

/// The body of the form is the header ([FormBuilder]) with the table parts, the
/// comment and the totals under it ([FormBody]). Returns whether a field of
/// [meta] is a subconto of an account; if so, the form needs the chart of
/// accounts and the kinds of subconto.
bool _needsAccounts(DocumentTypeMeta meta) =>
    meta.fields.any((f) => f.subcontoOf != null) ||
    meta.tables.any((t) => t.fields.any((f) => f.subcontoOf != null));

extension _DocumentHeader on _DocumentFormPageState {
  /// Loads the chart of accounts and the kinds of subconto before the form is
  /// built for the first time. If the chart cannot be loaded, the page shows
  /// the error with «Повторити», as when the document kinds cannot be loaded:
  /// without the chart the form's subconto would have no kind, no list and no
  /// explanation why. The kinds of subconto stay optional, as on every screen
  /// that shows subconto (the kind's code then names its catalog). «Повторити»
  /// asks the server again, since a provider keeps its error (the app does not
  /// retry).
  Future<void> _accountsLoaded() async {
    if (ref.read(accountsProvider).hasError) ref.invalidate(accountsProvider);
    if (ref.read(subcontoKindsProvider).hasError) {
      ref.invalidate(subcontoKindsProvider);
    }
    await Future.wait<Object?>([
      ref.read(accountsProvider.future),
      ref
          .read(subcontoKindsProvider.future)
          .then<Object?>((kinds) => kinds, onError: (Object _) => null),
    ]);
  }

  /// On a phone ([FormBody.flowsIn]) the body is one scroll: the [notes] above
  /// the header, the header, the table parts, «Коментар» with the totals and
  /// the [postings] panel ([_flowPostings]). So a tall strip («поза робочим
  /// періодом») scrolls away and the fields under it can be reached. Elsewhere
  /// the form shows the notes and the panel itself.
  Widget _body(
    DocumentEditor e, {
    required bool readOnly,
    List<Widget> notes = const [],
    Widget? postings,
    double? postingsExtent,
  }) {
    final meta = e.meta;
    final needsAccounts = _needsAccounts(meta);
    // Loaded before the first build ([_accountsLoaded]): the watch only
    // follows a change of the chart.
    final accounts = needsAccounts
        ? (ref.watch(accountsProvider).value ?? const <String, AccountMeta>{})
        : const <String, AccountMeta>{};
    final subcontoKinds = needsAccounts
        ? (ref.watch(subcontoKindsProvider).value ??
              const <String, SubcontoKind>{})
        : const <String, SubcontoKind>{};
    _analyticsOf(e);
    final tables = _tables(
      e,
      readOnly: readOnly,
      accounts: accounts,
      subcontoKinds: subcontoKinds,
    );
    // The header and the table parts (`FormBody`): while the header fits, the
    // table parts take the rest of the pane. A header taller than the room the
    // pane leaves above [_tablesInSight] scrolls on its own, and the table
    // parts stay in sight (a very low pane scrolls as a whole, and the table
    // parts are never lower than [DsForm.tableMinHeight]). The comment and the
    // totals stay at the bottom of the pane, outside the scroll, so they are
    // always visible. Ins in a header field or in «Коментар» adds a row to the
    // table part shown, as Ins in the table area does.
    // A low window keeps its height for the fields and the rows.
    final low = CompactWindow.lowOf(context);
    final header = Padding(
      padding: EdgeInsets.fromLTRB(
        DsPage.gutter,
        low ? 0 : DsSpace.xs,
        DsPage.gutter,
        low ? DsSpace.xxs : DsSpace.lg,
      ),
      child: DsCard(
        margin: EdgeInsets.zero,
        child: Padding(
          padding: EdgeInsets.symmetric(
            horizontal: DsSpace.xl,
            vertical: low ? DsSpace.xs : DsSpace.lg,
          ),
          child: _header(e, readOnly: readOnly, accounts, subcontoKinds),
        ),
      ),
    );
    return TableAreaKeys(
      onInsert: _insertRow(e, readOnly: readOnly),
      child: FormBody(
        fields: notes.isEmpty
            ? header
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [...notes, header],
              ),
        // On a phone the table parts are as tall as their rows (those of the
        // longest one, so switching tabs does not move what is under them).
        restExtent: _flowTablesExtent(e),
        // The cards of the table part shown are in the single scroll.
        restGrows: _tablesGrow(e),
        after: postings,
        afterExtent: postingsExtent,
        restMinHeight: DsForm.tableMinHeightFor(
          header: _tableSize.header,
          row: _tableSize.row,
        ),
        // A header taller than a low window scrolls above the eight rows of the
        // table parts that stay in sight. With empty or short table parts the
        // header gets more room: the count is the most rows of any table part,
        // so switching tabs does not move the header.
        restInSight: _tablesInSight(e, readOnly: readOnly),
        // The room of the form above the panel counts the footer at its actual
        // height (the totals of a document in a currency take three lines). A
        // footer no taller than [_footerInSight] changes nothing, so the
        // form is not rebuilt for it.
        onFooterHeight: (h) {
          final now = _footerHeight;
          final changes = now == null ? h > _footerInSight : h != now;
          if (mounted && changes) _update(() => _footerHeight = h);
        },
        rest: tables == null
            ? null
            : Padding(
                padding: const EdgeInsets.symmetric(horizontal: DsPage.gutter),
                child: _inTableSize(tables),
              ),
        footer: Padding(
          // In a low window the divider under it gives the space below.
          padding: EdgeInsets.fromLTRB(
            DsPage.gutter,
            low ? DsSpace.xxs : DsSpace.md,
            DsPage.gutter,
            low ? 0 : DsSpace.md,
          ),
          child: _footer(e, readOnly: readOnly),
        ),
      ),
    );
  }

  /// The height the table parts ask for in the single scroll of a phone
  /// ([FormBody.restExtent]). While their rows fit the least height of a table
  /// part ([DsForm.tableMinHeight], five rows), it is that height, and the
  /// totals and the postings follow right under them. A longer table part takes
  /// the scroll, and its rows scroll inside it. The height by the rows is for
  /// the grid to report (a request to the engine); a table part laid out as
  /// cards reports its own there.
  double? _flowTablesExtent(DocumentEditor e) =>
      _mostRows(e) < _rowsInLeastHeight ? DsForm.tableMinHeight : null;

  /// Whether the table part shown lays out its rows as cards in the single
  /// scroll of a phone ([FormBody.restGrows]).
  bool _tablesGrow(DocumentEditor e) {
    final tables = e.tables;
    if (tables.isEmpty) return false;
    return _cardsFlow(context, tables[_tableIndex.clamp(0, tables.length - 1)]);
  }

  /// The height of the table parts that stays in sight under a header taller
  /// than the pane: [DsForm.tableInSightFor] of the row count of the document's
  /// longest table part, under a grid header as tall as the grid laid it out
  /// (one line while the labels fit, `widenToLabels`; two lines for long
  /// labels). A low window keeps no room for the next row of a [readOnly]
  /// document, which takes none: the fields above get it.
  double _tablesInSight(DocumentEditor e, {required bool readOnly}) =>
      DsForm.tableInSightFor(
        _mostRows(e),
        header: _gridHeader ?? _tableSize.header,
        row: _tableSize.row,
        roomForNext: !(readOnly && CompactWindow.lowOf(context)),
      );

  /// The sizes of the table parts: the chosen density, but «Щільна» in a window
  /// too low for the rows of «Звичайна» ([DsBreakpoint.lowHeight]).
  DsGridSize get _tableSize =>
      CompactWindow.lowOf(context) ? DsGridSize.dense : DsGridSize.of(context);

  /// [child] in the theme that gives the table parts and the postings
  /// [_tableSize]. Always a `Theme`, so a resize keeps the state of the grids
  /// under it.
  Widget _inTableSize(Widget child) => Builder(
    // The ground of the place where it lies: a page or a white sheet.
    builder: (context) => Theme(
      data: DsGround.themeWith(Theme.of(context), _tableSize),
      child: child,
    ),
  );

  /// The least height of the form above the postings panel (the first pane of
  /// its divider): two rows of fields, the table parts in sight
  /// ([_tablesInSight]) and the footer. The panel takes what is left, not a
  /// fixed share, so a low window keeps [DsForm.tableBudgetRows] rows of the
  /// table.
  double _formInSight(DocumentEditor e, {required bool readOnly}) =>
      e.tables.isEmpty
      ? _formMinHeight
      : FormBody.fieldsInSight +
            _tablesInSight(e, readOnly: readOnly) +
            (_footerHeight ?? _footerInSight);

  /// The height the form counts for its footer until the footer is taller.
  double get _footerInSight => CompactWindow.lowOf(context)
      ? DsForm.footerInSightLow
      : DsForm.footerInSight;

  int _mostRows(DocumentEditor e) {
    var most = 0;
    for (final t in e.tables) {
      final n = e.doc!.rows(t.name).length;
      if (n > most) most = n;
    }
    return most;
  }

  /// «Номер», «Дата» and the fields of the type, laid out by the model (groups,
  /// spans); the server gives their states (`fieldStates`). The organization is
  /// the shell's, and the comment is under the table parts.
  Widget _header(
    DocumentEditor e,
    Map<String, AccountMeta> accounts,
    Map<String, SubcontoKind> subcontoKinds, {
    required bool readOnly,
  }) {
    final doc = e.doc!;
    final meta = e.meta;
    final blocks = _blocks;
    final standard = {for (final f in meta.standardFields) ?f.role};
    // «Внутрішній №» is read-only by the server's `fieldStates.number`. In a
    // new document the empty field says that the program assigns the number on
    // save, as for the code of a new catalog item.
    final number = meta.fieldByRole(FieldRole.number) ?? _numberField;
    // A block «Аналітика» expands into the fields of the types the organization
    // keeps on the document date; «Адреса витрат» into the account, its
    // subconto and the types on it.
    final fields = [
      doc.isNew ? number.copyWith(hint: DocNumber.onSaveHint) : number,
      meta.fieldByRole(FieldRole.date) ?? _dateField,
      for (final f in blocks.expand(
        meta.fields,
        values: doc.header,
        accounts: accounts,
        kinds: subcontoKinds,
      ))
        if (!_standardNames.contains(f.name) &&
            (f.role == null || !standard.contains(f.role)))
          f
              .resolveFor(doc.header, accounts, subcontoKinds)
              // «Контрагент» of a money document: «Постачальник»,
              // «Покупець»… by the operation
              .labelledByRoleIn(doc.header),
    ];
    final names = _blockNames;
    // A new version of the document (opened, re-read) starts the editors
    // afresh instead of keeping the text typed into the replaced one.
    if (_headerGeneration != e.generation) {
      _headerGeneration = e.generation;
      _headerKey = GlobalKey<FormBuilderState>();
    }
    return FormBuilder(
      key: _headerKey,
      fields: fields,
      values: blocks.flatten(
        {...doc.header, 'number': doc.number, 'date': doc.date},
        meta.fields,
        accounts: accounts,
        names: (id) => names[id],
      ),
      states: doc.fieldStates,
      errors: e.validationErrors,
      readOnly: readOnly,
      reading: readOnly,
      org: doc.org,
      // A field of a block's type chooses in the context of its block.
      choice: (f) =>
          _headerChoice(AnalyticsBlocks.fieldOfChoice(meta.fields, f.name)),
      autofocus: doc.isNew ? 'date' : null,
      onExplain: _opener == null ? null : (field) => _explain('field:$field'),
      // The values a module put, until the document is saved.
      marked: e.assistedPaths,
      onChanged: (name, value, {repr, required commit}) {
        _noteTyping(name, commit: commit);
        switch (name) {
          case 'date':
            e.setDate(value?.toString(), commit: commit);
          case 'number':
            e.setNumber(value?.toString());
          default:
            if (!e.setBlockField(
              null,
              -1,
              name,
              value,
              repr: repr,
              commit: commit,
              accounts: accounts,
            )) {
              e.setHeader(name, value, repr: repr, commit: commit);
            }
        }
      },
    );
  }

  /// Loads the types that the document's «Аналітика» blocks show: the fields of
  /// `analytics.field.list` for its organization, date and type
  /// ([analyticsFieldsProvider]). A document type without a block reads
  /// nothing. While the fields load (or if they do not load), there is no type
  /// field: the block shows nothing, and the rest of the form stays as it was.
  void _analyticsOf(DocumentEditor e) {
    final doc = e.doc!;
    final meta = e.meta;
    final has =
        AnalyticsBlocks.anyIn(meta.fields) ||
        meta.tables.any((t) => AnalyticsBlocks.anyIn(t.fields));
    if (!has || doc.org.isEmpty || doc.date.isEmpty) {
      _blocks = AnalyticsBlocks.none;
      _blocksFrom = null;
      _blockNames = const {};
      return;
    }
    final fields = ref
        .watch(
          analyticsFieldsProvider((
            org: doc.org,
            date: doc.date,
            docType: doc.type,
          )),
        )
        .value;
    if (!identical(fields, _blocksFrom)) {
      _blocksFrom = fields;
      _blocks = fields == null ? AnalyticsBlocks.none : AnalyticsBlocks(fields);
    }
    _blockNames = _blockNamesOf(e, _blocks);
  }

  /// The names of the block values of the document: those chosen in the form
  /// ([DocumentEditor.blockNames]) and the rest, read once by id
  /// ([catalogItemNameProvider]); values the server gave come with their names
  /// (`<path>$`) and are not requested.
  Map<String, String> _blockNamesOf(DocumentEditor e, AnalyticsBlocks blocks) {
    if (blocks.fields.isEmpty) return const {};
    final doc = e.doc!;
    final out = {...e.blockNames};
    void read(Map<String, Object?> values, List<FieldMeta> fields) {
      for (final u in blocks.unnamed(values, fields)) {
        if (out.containsKey(u.id)) continue;
        final name = ref
            .watch(catalogItemNameProvider((type: u.catalog, id: u.id)))
            .value;
        if (name != null) out[u.id] = name;
      }
    }

    read(doc.header, e.meta.fields);
    for (final t in e.meta.tables) {
      if (!AnalyticsBlocks.anyIn(t.fields)) continue;
      for (final row in doc.rows(t.name)) {
        read(row, t.fields);
      }
    }
    return out;
  }

  /// The order of the form's error places; a block counts as the fields of its
  /// types.
  FormOrder _orderOf(DocumentEditor e) => FormOrder.ofDocument(
    e.meta,
    blocks: _blocks,
    header: e.doc?.header ?? const {},
    accounts: ref.read(accountsProvider).value ?? const {},
  );

  /// «Коментар» and, to the right of it, the document totals.
  Widget _footer(DocumentEditor e, {required bool readOnly}) {
    final doc = e.doc!;
    final model = e.meta.fieldByRole(FieldRole.comment) ?? _commentField;
    // One line, as a requisite of the form; a document's long text goes into a
    // separate field.
    final comment = FieldMeta(
      name: model.name,
      label: model.label,
      kind: FieldKind.string,
      hint: model.hint,
      readOnly: model.readOnly,
    );
    final view = doc.fieldStates.viewOf(comment, doc.header);
    final window = MediaQuery.sizeOf(context);
    final commentError = e.validationErrors.fieldMessage('comment');
    // A document that is only read says nothing about an empty comment.
    final editor =
        readOnly && doc.comment.trim().isEmpty && commentError == null
        ? const SizedBox.shrink()
        : DsReadView(
            on: readOnly,
            child: DsChangedMark(
              marked: e.assistedPaths.contains('comment'),
              child: FieldEditor(
                key: ValueKey('header:comment:${e.generation}'),
                focusNode: _commentFocus,
                meta: view.meta,
                value: doc.comment,
                readOnly: readOnly,
                stateHint: view.hint,
                errorText: commentError,
                labelAside: CompactWindow.lowOf(context),
                onChanged: (v, _, {required commit}) {
                  _noteTyping('comment', commit: commit);
                  e.setComment(v?.toString() ?? '');
                },
              ),
            ),
          );
    final totals = _Totals(
      totals: documentTotals(doc, meta: e.meta),
      reading: readOnly,
      // A total the server explains (`fieldStates["total:<key>"]`):
      // «?» and Shift+F1 on it, while the form is the saved version.
      explained: (key) =>
          _opener != null && doc.fieldStates.isTotalExplained(key),
      onExplain: (key) => _explain(FieldStates.totalPath(key)),
    );
    // A phone: the totals over «Коментар», each the whole width.
    if (DsBreakpoint.isPhone(window.width)) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          totals,
          const SizedBox(height: DsSpace.md),
          editor,
        ],
      );
    }
    // «Коментар» keeps at least [_commentMinShare] of the width: totals that do
    // not fit beside it wrap onto a second line instead of squeezing it (≈ 190
    // px for a payroll at 1100).
    final strip = LayoutBuilder(
      builder: (context, constraints) => Row(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          Expanded(child: editor),
          // Without totals the comment ends where the fields above it do.
          if (totals.totals.isNotEmpty) ...[
            const SizedBox(width: DsSpace.xxl),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: math.max(
                  0,
                  constraints.maxWidth * (1 - _commentMinShare) - DsSpace.xxl,
                ),
              ),
              child: KeepClear(child: totals),
            ),
          ],
        ],
      ),
    );
    if (totals.totals.isEmpty) return strip;
    return Padding(
      padding: EdgeInsets.only(
        top: CompactWindow.lowOf(context) ? 0 : DsSpace.md,
      ),
      child: strip,
    );
  }

  /// Context of the choice parameters of the header field [field]: the
  /// form's values at the moment the picker opens.
  ChoiceRequest _headerChoice(String field) {
    final d = _editor!.doc!;
    return (
      form: ChoiceForm.document(d.type),
      field: field,
      table: null,
      org: d.org,
      date: d.date,
      values: d.header,
      row: null,
    );
  }
}

/// The least height of the form above the postings panel for a document without
/// table parts.
const double _formMinHeight = 320;

/// The number of rows that fit into [DsForm.tableMinHeight], including the
/// place for the next row.
const _rowsInLeastHeight = 5;

/// The least share of the footer width that «Коментар» keeps beside the totals:
/// at 1280 px the totals of a document in a currency (six figures) then take
/// two lines, not three, and leave the table its rows, and the comment keeps
/// more than ≈ 190 px.
const _commentMinShare = 0.3;

/// The standard requisites that the form shows separately from the fields of
/// the type (an older server lists them among the fields).
const _standardNames = {'number', 'date', 'org', 'comment'};

class _Totals extends StatelessWidget {
  const _Totals({
    required this.totals,
    required this.reading,
    required this.explained,
    required this.onExplain,
  });

  final List<DocumentTotal> totals;

  /// The read view of a document that cannot be changed: the grand total is the
  /// large figure under the table.
  final bool reading;

  /// Whether the total with this key has its own explanation.
  final bool Function(String key) explained;

  /// «Пояснення розрахунку» of the total with the key.
  final void Function(String key) onExplain;

  @override
  Widget build(BuildContext context) {
    if (totals.isEmpty) return const SizedBox.shrink();
    final theme = Theme.of(context);
    // The totals strip in the semantics tree is `status:totals`, and each
    // figure is `status:totals.<key>` (`amount`, `vat`, `total`, `dr`, `cr`…).
    // A figure's node says its caption and value, so a script reads
    // «Всього\n1 200,00» by its address instead of guessing the strip from the
    // shape of its text.
    //
    // The totals close the document on a tile of their own, as high as the field
    // beside it; in the read view they stand on the page like the values, as
    // far from the edge of the page as they do on the tile.
    if (reading) {
      return Padding(
        padding: const EdgeInsets.symmetric(horizontal: DsSpace.xl),
        child: _figures(context, theme),
      );
    }
    return DecoratedBox(
      decoration: BoxDecoration(
        color: theme.colorScheme.secondaryContainer,
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: DsSpace.xl,
          vertical: DsSpace.xxs,
        ),
        child: _figures(context, theme),
      ),
    );
  }

  Widget _figures(BuildContext context, ThemeData theme) => figureGroup(
    'totals',
    Wrap(
      spacing: DsSpace.xxl,
      runSpacing: DsSpace.sm,
      alignment: WrapAlignment.end,
      children: [
        for (final t in totals)
          Column(
            crossAxisAlignment: CrossAxisAlignment.end,
            mainAxisSize: MainAxisSize.min,
            children: [
              figureCaption(
                'status:totals.${t.key}',
                Text(
                  t.label,
                  key: Key('total-label-${t.key}'),
                  style: theme.textTheme.bodySmall,
                ),
              ),
              _figure(context, t),
            ],
          ),
      ],
    ),
  );

  Widget _figure(BuildContext context, DocumentTotal t) {
    final id = 'status:totals.${t.key}';
    final Widget value = Text(
      t.text,
      key: Key('total-${t.key}'),
      // The grand total stands out from the other figures; the others are
      // strong body text, so the six totals of a document in a currency take
      // two short lines and leave the table its rows.
      // In the read view it is the one large figure; a low window keeps its
      // height for the rows.
      style: t.key == 'total'
          ? (reading && !CompactWindow.lowOf(context)
                    ? DsText.headline(context)
                    : DsText.title(context))
                .tabular
                .copyWith(color: DsColors.of(context).grandTotal)
          : DsText.strong(context).tabular,
    );
    if (!explained(t.key)) return figureNode(id, t.label, value);
    // The focus is inside the figure's node (a script reads the keyboard's
    // location by its address); «?» is beside the node, so the figure still
    // says its caption and value.
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        figureNode(
          id,
          t.label,
          _ExplainedTotal(
            totalKey: t.key,
            onExplain: () => onExplain(t.key),
            child: value,
          ),
        ),
        ExplainButton.field(
          key: Key('total-${t.key}-explain'),
          field: 'totals.${t.key}',
          onPressed: () => onExplain(t.key),
        ),
      ],
    );
  }
}

/// The value of a total with an explanation (`fieldStates["total:<key>"]`): it
/// has the corner mark of an explained number and is a Tab stop. Shift+F1,
/// Enter or Space opens the card, as on a value of the card itself. The «?» for
/// the mouse is beside it ([_Totals]).
class _ExplainedTotal extends StatefulWidget {
  const _ExplainedTotal({
    required this.totalKey,
    required this.onExplain,
    required this.child,
  });

  final String totalKey;
  final VoidCallback onExplain;
  final Widget child;

  @override
  State<_ExplainedTotal> createState() => _ExplainedTotalState();
}

class _ExplainedTotalState extends State<_ExplainedTotal> {
  bool _focused = false;

  KeyEventResult _onKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final keyboard = HardwareKeyboard.instance;
    final key = event.logicalKey;
    final plain =
        !keyboard.isShiftPressed &&
        !keyboard.isControlPressed &&
        !keyboard.isAltPressed &&
        !keyboard.isMetaPressed &&
        (key == LogicalKeyboardKey.enter ||
            key == LogicalKeyboardKey.numpadEnter ||
            key == LogicalKeyboardKey.space);
    if (!plain && !AppCommands.isExplain(event)) return KeyEventResult.ignored;
    widget.onExplain();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Focus(
      key: Key('total-${widget.totalKey}-explain-focus'),
      onKeyEvent: _onKey,
      onFocusChange: (focused) {
        if (mounted) setState(() => _focused = focused);
      },
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(
            DsShape.of(context).radiusControl,
          ),
          border: Border.all(
            color: _focused ? scheme.primary : Colors.transparent,
            width: DsTrace.frameWidth,
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xs),
          child: ExplainMark(child: widget.child),
        ),
      ),
    );
  }
}
