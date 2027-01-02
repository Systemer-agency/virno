part of 'catalog_item_form.dart';

/// The view of the card: the page or the card opened from a field around
/// the fields of [FormBuilder], the table parts and what the type adds.
extension _CatalogItemView on _CatalogItemFormState {
  String get _title {
    final item = _item;
    if (item == null) return meta.label;
    final label = item.kindLabel(meta.label);
    if (!item.isNew) return '$label: ${item.display}';
    return item.isGroup ? '$label: нова група' : '$label: створення';
  }

  PrintButton _printButton(List<PrintFormMeta> forms) => PrintButton(
    key: const Key('catalog-print'),
    idPrefix: 'catalog-print',
    forms: forms,
    busy: printing,
    enabled: !dirty,
    onPrint: (f) => unawaited(_printItem(f)),
  );

  Widget _buildPage(
    CatalogItem? item,
    List<PrintFormMeta> printForms,
    List<AppAction> actions,
    List<PlaceButton> refusal,
  ) => CatalogItemPageFrame(
    title: _title,
    dirty: dirty,
    deletionMark: item?.deletionMark ?? false,
    scope: _scope,
    onClose: () => unawaited(close()),
    print: printForms.isEmpty ? null : _printButton(printForms),
    onHistory: item == null || item.isNew
        ? null
        : () =>
              unawaited(_host.currentState?.run(CatalogItemActionIds.history)),
    actions: [
      for (final a in actions)
        if (a.id != CatalogItemActionIds.print &&
            a.id != CatalogItemActionIds.printSave &&
            a.id != CatalogItemActionIds.history)
          a.id,
    ],
    // The fields once the item has come and the page has come in
    // ([PageEntrance]); a spinner only past the threshold of loading.
    child: DsDataSwitcher(
      state: _loadError != null
          ? 'error'
          : item == null || !pageEntered
          ? 'loading'
          : 'item',
      child: _loadError != null
          ? ErrorPanel(error: _loadError!, onRetry: _load)
          : item == null || !pageEntered
          ? const LoadingIndicator()
          : _buildForm(item, refusal: refusal),
    ),
  );

  /// The card opened from a field: the quick card for a new element, the full
  /// one for a saved element or a group, as wide and tall as a table part needs
  /// ([CatalogItemCardFrame]).
  Widget _buildCard(
    CatalogItem? item,
    List<PrintFormMeta> printForms,
    List<PlaceButton> refusal,
  ) {
    final quick = item != null && item.isNew && !item.isGroup;
    // «Усі реквізити» of the quick card brings the table parts and the room
    // of the full card.
    final compact = quick && !_allFields;
    final tables =
        item != null &&
        !compact &&
        !item.isGroup &&
        catalogTablesShown(meta, item.data, item.fieldStates).isNotEmpty;
    return CatalogItemCardFrame(
      type: meta.code,
      title: _title,
      dirty: dirty,
      size: compact
          ? CardSize.compact
          : (tables ? CardSize.fill : CardSize.full),
      scope: _scope,
      onClose: () => unawaited(close()),
      print: printForms.isEmpty ? null : _printButton(printForms),
      child: _loadError != null
          ? SizedBox(
              height: DialogSize.minHeight,
              child: ErrorPanel(error: _loadError!, onRetry: _load),
            )
          : item == null
          ? const SizedBox(
              height: DialogSize.minHeight / 2,
              child: LoadingIndicator(),
            )
          : _buildForm(item, quick: quick, fit: !tables, refusal: refusal),
    );
  }

  /// The «Код» field, labeled with what the type says its items keep there
  /// (`codeLabel`: «Табельний номер» for an employee). For a new item it says
  /// an empty code is assigned on save, because the server numbers every
  /// catalog that way (`catalog.save`, the engine's `next_code`), whatever the
  /// type.
  FieldMeta _codeField(CatalogItem item) => FieldMeta(
    name: 'code',
    label: meta.codeLabel,
    kind: FieldKind.string,
    semantic: FieldSemantic.code,
    hint: item.isNew ? codeOnSaveHint : null,
  );

  /// «Назва», labeled by the type (`nameLabel`: «Прізвище, ім'я, по батькові»).
  /// A name that the server composes when left blank (`nameOptional`) is not
  /// required, and the field says how it is composed.
  FieldMeta get _nameField => FieldMeta(
    name: 'name',
    label: meta.nameLabel,
    kind: FieldKind.string,
    required: !meta.nameOptional,
    hint: meta.nameOptional ? meta.nameHint : null,
  );

  /// A «Назва» the server composes on save (`nameComputed`): read-only, not a
  /// Tab / Enter stop and left out of the quick card; the hint says where it
  /// comes from.
  FieldMeta get _computedName => FieldMeta(
    name: 'name',
    label: meta.nameLabel,
    kind: FieldKind.string,
    readOnly: true,
    computed: true,
    hint: meta.nameHint,
  );

  /// The field that gets focus when the name is computed: the first empty
  /// required field (the typed surname already fills «Прізвище»), otherwise the
  /// first field the user fills (shown, editable, and in the quick card if
  /// [quick]).
  String? _firstEditable(CatalogItem item, bool quick) {
    String? first;
    for (final field in meta.fields) {
      final FieldView(meta: f, :visible) = item.fieldStates.viewOf(
        field,
        item.data,
      );
      final shown =
          !quick || isQuickField(f, quick: meta.quick, prefilled: _prefilled);
      if (!visible || f.readOnly || f.computed || !shown) continue;
      first ??= f.name;
      final v = item.data[f.name];
      if (f.required && (v == null || v.toString().trim().isEmpty)) {
        return f.name;
      }
    }
    return first;
  }

  /// Why the whole card is read-only (the server's `fieldStates[""]`: no right
  /// to change the item); `null` if it is not. The reason is the text of the
  /// rejection of «Записати».
  String? _readOnlyReason(CatalogItem item) {
    final whole = item.fieldStates.stateOf('');
    return whole.isReadOnly ? whole.hint ?? '' : null;
  }

  /// The types in the card's «Аналітика» block (those of organization [org]
  /// today, [analyticsFieldsProvider]) and the names of its values: the ones
  /// chosen in the form, and the others read once by id. A catalog without a
  /// block reads nothing.
  (AnalyticsBlocks, Map<String, String>) _cardBlocks(
    CatalogItem item,
    String? org,
  ) {
    if (org == null || !AnalyticsBlocks.anyIn(meta.fields)) {
      return (AnalyticsBlocks.none, const {});
    }
    final fields = ref
        .watch(
          analyticsFieldsProvider((
            org: org,
            date: Fmt.iso(DateTime.now()),
            docType: null,
          )),
        )
        .value;
    if (fields == null) return (AnalyticsBlocks.none, const {});
    final blocks = AnalyticsBlocks(fields);
    final names = {..._blockNames};
    for (final u in blocks.unnamed(item.data, meta.fields)) {
      if (names.containsKey(u.id)) continue;
      final name = ref
          .watch(catalogItemNameProvider((type: u.catalog, id: u.id)))
          .value;
      if (name != null) names[u.id] = name;
    }
    return (blocks, names);
  }

  Widget _buildForm(
    CatalogItem item, {
    bool quick = false,
    bool fit = false,
    List<PlaceButton> refusal = const [],
  }) {
    ref.watch(activeOrgIdProvider);
    final org = _orgOf(item);
    final readOnlyReason = _readOnlyReason(item);
    final readOnly = readOnlyReason != null;
    final nameComputed = meta.nameComputed && !item.isGroup;
    // The quick form showing everything after «Усі реквізити».
    final compact = quick && !_allFields;
    final (blocks, names) = _cardBlocks(item, org);
    Widget form = FormBuilder(
      key: _form,
      onAllFieldsChanged: _onAllFields,
      fields: [
        // An internal program code is not an item detail, and nobody changes
        // it.
        if (!item.internalCode) _codeField(item),
        if (nameComputed) _computedName else _nameField,
        // The «Аналітика» block holds the fields of the types the organization
        // keeps.
        if (!item.isGroup) ...blocks.expand(meta.fields, values: item.data),
      ],
      values: blocks.flatten(
        {...item.data, 'code': item.code, 'name': item.name},
        meta.fields,
        names: (id) => names[id],
      ),
      onChanged: _onField,
      readOnly: readOnly,
      // A server warning about a field (the check digit of a code) stays under
      // it, on its state line, until the field changes.
      states: item.fieldStates.withNotes(_fieldWarnings(item)),
      errors: _errors,
      quick: quick,
      quickFields: meta.quick,
      prefilled: _prefilled,
      org: org,
      choice: (f) =>
          _choiceFor(AnalyticsBlocks.fieldOfChoice(meta.fields, f.name)),
      // Focus goes where it was before the first save of the item (its own
      // address is a new page), otherwise to the first field to fill (a name
      // the server keeps read-only, taken from the chosen individual, is not a
      // stop either).
      autofocus:
          widget.focus?.field ??
          (nameComputed || item.fieldStates.stateOf('name').isReadOnly
              ? _firstEditable(item, quick)
              : 'name'),
    );
    // «Група» of a hierarchical catalog is chosen among the groups, not by
    // a field of the model.
    if (meta.hierarchical && !compact) {
      form = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: SizedBox(
              width: DsForm.spanM * DsForm.track + DsForm.gap,
              child: _parentField(item, readOnly: readOnly),
            ),
          ),
          const SizedBox(height: DsForm.gap),
          form,
        ],
      );
    }
    final fields = _withPanels(
      item,
      _withTables(
        item,
        Padding(padding: DsPage.body, child: form),
        quick: compact,
      ),
    );
    // Steps through the last save's error locations one by one.
    return CallbackShortcuts(
      bindings: {
        FormErrorNote.nextKey: () => _stepError(forward: true),
        FormErrorNote.previousKey: () => _stepError(forward: false),
      },
      child: Column(
        // [fit]: a card as high as its fields (no table part to fill it).
        mainAxisSize: fit ? MainAxisSize.min : MainAxisSize.max,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // The strips over the fields come and go smoothly.
          DsBannerStack(
            children: [
              // The whole card is read-only: the reason once, over the fields
              // (as the strip of a document of a closed period).
              if (readOnlyReason != null && readOnlyReason.isNotEmpty)
                NoticeBanner(
                  key: const Key('catalog-read-only-note'),
                  tone: StatusTone.info,
                  icon: DsIcons.lock,
                  strip: true,
                  text: readOnlyReason,
                ),
              // Who else has the item open.
              ObjectPresence(
                object: item.id == null ? null : catalogPresence(item.id!),
                editing: dirty,
              ),
              // Says what of the initial body the card did not take, so it is
              // not lost: the same strip as over a document form.
              if (_notAccepted.isNotEmpty)
                NoticeBanner(
                  key: const Key('prepared-not-accepted'),
                  tone: StatusTone.warning,
                  strip: true,
                  text: 'Не все з підготовленого вмісту прийнято',
                  details: _notAccepted,
                  onClose: _closeNotAccepted,
                ),
              if (_saveError case final error?)
                KeyedSubtree(
                  key: _errorNoteKey,
                  child: FormErrorNote(
                    error: error,
                    errors: _errors,
                    // The card lists every message, including those under the
                    // fields, because a cell shows its message only on hover.
                    unshown: _errors.all,
                    stops: _errorStops,
                    onNext: () => _stepError(forward: true),
                    onClose: _closeBanner,
                    focusNode: _errorNoteFocus,
                    pulse: _errorNotePulse,
                    // Shows what the modules put next to the error.
                    actions: refusal.isEmpty
                        ? null
                        : PlaceActions(actions: refusal),
                  ),
                ),
              // Warnings that name no field of the card (a row of a table part,
              // the whole item): over the fields, as in a document.
              if (_otherWarnings(item) case final other when other.isNotEmpty)
                ServerNotices(
                  other,
                  key: const Key('catalog-warnings'),
                  strip: true,
                ),
            ],
          ),
          // An action at work; not one that waits for the dialog it opened.
          ValueListenableBuilder<int>(
            valueListenable: DialogHost.openCount,
            builder: (context, _, _) {
              final host = ActionHost.of(context);
              return BusyBar(busy: host.busy && !host.waitsForDialog);
            },
          ),
          // The kinds of objects the reference fields name that the user cannot
          // open or create (`refAccess`).
          if (fit)
            Flexible(
              child: RefAccessScope(access: item.refAccess, child: fields),
            )
          else
            Expanded(
              child: RefAccessScope(access: item.refAccess, child: fields),
            ),
        ],
      ),
    );
  }

  /// The card field named by a server warning (`data.edrpou` → `edrpou`,
  /// `name`, `code`); `null` if it names none of the card's fields.
  String? _warningField(CatalogItem item, String path) {
    final name = path.startsWith('data.') ? path.substring(5) : path;
    if (name == 'code' || name == 'name') return name;
    if (item.isGroup) return null;
    return meta.fields.any((f) => f.name == name) ? name : null;
  }

  /// The item's warnings shown under their fields (field → texts): a field's
  /// state line holds a whole notice in one line ([ServerNotice.line]: the
  /// message, why and what to do).
  Map<String, String> _fieldWarnings(CatalogItem item) {
    final out = <String, String>{};
    for (final w in item.warnings) {
      final f = _warningField(item, w.field);
      if (f == null) continue;
      out[f] = out[f] == null ? w.line : '${out[f]}\n${w.line}';
    }
    return out;
  }

  /// The warnings that name no field of the card.
  List<ServerNotice> _otherWarnings(CatalogItem item) => [
    for (final w in item.warnings)
      if (_warningField(item, w.field) == null) w,
  ];

  /// «Група»: a read-only card shows it without the buttons that move it.
  Widget _parentField(CatalogItem item, {required bool readOnly}) =>
      DsValueField(
        label: 'Група',
        text: item.parent == null
            ? '— (верхній рівень)'
            : (_parentRepr ?? item.parent!),
        actions: [
          if (item.parent != null && !readOnly)
            DsFieldButton(
              id: 'parent-top',
              tooltip: 'Перенести на верхній рівень',
              icon: DsIcons.close,
              onPressed: () => _setParent(null, null),
            ),
          if (!readOnly)
            DsFieldButton(
              id: 'parent-pick',
              tooltip: 'Вибрати групу',
              icon: DsIcons.more,
              onPressed: () => unawaited(_pickParent()),
            ),
        ],
      );

  /// Puts the card's fields in one scroll (`FormBody`), like a document header:
  /// an item with table parts shows them below its fields, where they take the
  /// rest of the pane and never less than [DsForm.tableMinHeight]. The quick
  /// card leaves them under «Усі реквізити»; a read-only table without rows is
  /// left out.
  ///
  /// On a phone ([FormBody.flowsIn]) a table part shown as cards sits in the
  /// card's single scroll at the height of its cards ([FormBody.restGrows]), as
  /// in a document form.
  Widget _withTables(CatalogItem item, Widget fields, {bool quick = false}) {
    final tables = item.isGroup || quick
        ? const <TableMeta>[]
        : catalogTablesShown(meta, item.data, item.fieldStates);
    if (tables.isEmpty) return FormBody(fields: fields);
    final shown = _tablesKey.currentState?.selectedTable;
    final table = tables.where((t) => t.name == shown).followedBy(tables).first;
    final grows =
        FormBody.flowsIn(context) &&
        _layoutChoice(table.name).resolve(MediaQuery.sizeOf(context).width) ==
            GridLayout.cards;
    return FormBody(
      fields: fields,
      restMinHeight: DsForm.tableMinHeight,
      // The main table keeps its rows in sight under fields taller than the
      // pane, as the table parts of a document.
      restInSight: _tablesInSight(item, tables),
      restGrows: grows,
      rest: CatalogTablesPanel(
        key: _tablesKey,
        tables: tables,
        source: _tableSource,
        org: _orgOf(item),
        layoutChoiceOf: _layoutChoice,
        grows: grows,
        onShown: (_) => _onLayoutChosen(),
        // A two-line header keeps the eight rows in view too.
        onHeaderHeight: (h) {
          if (mounted &&
              h != (_gridHeader ?? GridStyle.headerHeightOf(context, 1))) {
            setState(() => _gridHeader = h);
          }
        },
      ),
    );
  }

  /// The height the table parts of [item] keep in sight
  /// ([DsForm.tableInSightFor] of their most rows).
  double _tablesInSight(CatalogItem item, List<TableMeta> tables) {
    var most = 0;
    for (final t in tables) {
      final n = catalogTableRows(item.data, t.name).length;
      if (n > most) most = n;
    }
    // The card's table part panel (`CatalogTablesPanel`) pads them.
    return DsForm.tableInSightFor(
          most,
          header: _gridHeader ?? GridStyle.headerHeightOf(context, 1),
        ) +
        DsSpace.sm +
        DsPage.gutter;
  }

  /// The right panel of a saved element: an extension's
  /// [CatalogExtension.side], otherwise the extensions' tabs followed, for an
  /// item that is analytics, by «Проводки»; a single tab is shown without the
  /// tab strip. `null` if there is nothing to show.
  Widget? _sidePanel(CatalogFormContext ctx, String id) {
    final ext = _extension;
    if (ext.hasSide) return ext.side(ctx);
    final tabs = [
      ...ext.tabs(ctx),
      if (objectEntriesShown(
        meta,
        ref.watch(reportsMetaProvider).value,
        runnable: menuReportsRunnable(ref),
      ))
        CatalogSideTab(
          'Проводки',
          key: const Key('catalog-tab-entries'),
          ObjectEntriesPanel(
            key: ValueKey('entries:$id'),
            type: meta.code,
            item: id,
            subtype: ctx.item.subtype,
            org: ctx.org,
          ),
        ),
    ];
    return switch (tabs) {
      [] => null,
      [final one] => one.child,
      _ => SectionTabs(
        key: ValueKey('catalog-side:${meta.code}:$id'),
        tabs: [for (final t in tabs) AppTab(t.label, key: t.key)],
        children: [for (final t in tabs) t.child],
      ),
    };
  }

  /// What the type adds to the card page ([catalogExtensionsOf]): the wrapping
  /// of an element's fields and the right panel of a saved element
  /// ([_sidePanel]), on a divider the user can drag
  /// (`split.catalogCard.<type>`). A type that keeps files (`attachments`) gets
  /// the «Файли» panel, also for a new element («Записати й додати файл»). A
  /// card opened from a field has none of these.
  Widget _withPanels(CatalogItem item, Widget fields) {
    final ext = _extension;
    if (widget.embedded || item.isGroup) return fields;
    final entries = objectEntriesShown(
      meta,
      ref.watch(reportsMetaProvider).value,
      runnable: menuReportsRunnable(ref),
    );
    if (ext.isEmpty && meta.attachments == null && !entries) return fields;
    final ctx = _contextOf(item);
    fields = ext.wrap(ctx, fields);
    final id = item.id;
    final own = id == null ? null : _sidePanel(ctx, id);
    final files = meta.attachments == null
        ? null
        : AttachmentsPanel(
            key: const Key('catalog-attachments'),
            owner: item.id,
            readOnly: _readOnlyReason(item) != null,
            ensureOwner: () async => await _save() ? _item?.id : null,
          );
    final side = switch ((own, files)) {
      (final o?, final f?) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Expanded(child: o),
          const Divider(height: 1),
          Expanded(child: f),
        ],
      ),
      (final o?, null) => o,
      (null, final f?) => f,
      (null, null) => null,
    };
    if (side == null) return fields;
    final tables = catalogTablesShown(meta, item.data, item.fieldStates);
    return SplitPane(
      id: 'catalogCard.${meta.code}',
      initialSecond: 0.3,
      // The fields above the main table keep its rows; the panel takes what is
      // left.
      minFirst: tables.isEmpty
          ? _cardMinHeight
          : FormBody.fieldsInSight + _tablesInSight(item, tables),
      // On a short window or a phone the panel keeps its tabs, controls and
      // three rows of its table in view; a panel with a title and a few rows
      // asks for less and leaves the space to the fields.
      minSecond:
          (own != null ? ext.sideMin : null) ??
          (CompactWindow.of(context)
              ? DsForm.panelInSightPhone
              : DsForm.panelInSight),
      // The pane paints its own background, and the checkboxes' ink needs a
      // Material above them and below that background.
      first: Material(type: MaterialType.transparency, child: fields),
      second: side,
    );
  }
}

/// Minimum height of the fields above the panel in a card without table parts.
const double _cardMinHeight = 160;

/// The hint inside a new item's empty code field: the program assigns the next
/// number if the item is saved without one. Kept short because the code is a
/// narrow field and the hint is cut to one line inside it: «Присвоїть програма
/// під час запису» would lose its end at 1440×900.
const codeOnSaveHint = 'Присвоїть програма';
