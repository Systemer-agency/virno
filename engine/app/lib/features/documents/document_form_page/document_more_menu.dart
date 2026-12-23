part of 'document_form_page.dart';

/// Entries of «⋮» that open a tab of the postings panel (also reachable from
/// the panel header). A label shows its key if it has one
/// (`AppCommands.withKey`).
const _panelMenu = [
  (
    'movements',
    PanelTabs.gl,
    Icons.account_balance_outlined,
    'Результат проведення',
    _postingsKey,
  ),
  (
    'related',
    PanelTabs.related,
    Icons.account_tree_outlined,
    'Структура підпорядкованості',
    null,
  ),
  ('versions', PanelTabs.versions, Icons.history, 'Історія версій', null),
];

/// F1: the help of the place.
const _helpKey = SingleActivator(LogicalKeyboardKey.f1);

/// The entry of «⋮» and of the title menu that copies the number and date of a
/// saved document.
const _copyNumberLabel = 'Копіювати номер і дату';

/// Why a new document has no number to copy or change yet.
const _numberOnSave = '${DocNumber.label} присвоїть програма під час запису';

/// The text of the dialog «Змінити внутрішній №» of [doc]: what number it
/// has, what the new one must be and what happens to a posted document.
String changeNumberMessage(Document doc) {
  final year = doc.date.length >= 4 ? doc.date.substring(0, 4) : '';
  return [
    'Зараз: ${doc.number ?? ''} від ${Fmt.date(doc.date)}.',
    'Новий номер не повинен повторюватися серед документів цього виду '
        'організації за $year рік.',
    if (doc.isPosted) 'Документ буде перепроведено.',
    'Зміну буде записано в журнал змін.',
  ].join(' ');
}

/// «РН-000029 від 20.11.2026» — the subtitle of the form, copied as shown.
String _numberAndDate(Document doc) =>
    '${doc.number ?? '(новий)'} від ${Fmt.date(doc.date)}';

/// The form's «⋮» (Інші дії) is the single menu of its actions
/// (`ActionMoreButton`). It lists the form's actions that no button shows, then
/// the entries of the form: the deletion mark and the copy (commands of the
/// model), «Ввести на підставі», the entries that modules add
/// ([DocumentExtension.menu]: the XML for the DPS from `regforms`), the help
/// and the tabs of the postings panel. It is a cascade, like the menu of a
/// desktop form: «Ввести на підставі» opens its kinds beside it.
///
/// Every entry is a node of the semantics tree with the identifier
/// `action:<key>` (`action:doc-based-on`, `action:based-on-<type>`,
/// `action:open-panel-movements`), so a harness and Playwright find the entries
/// without clicking by coordinates.
///
/// On a phone the title bar shows no buttons but «Записати» and «Провести»: the
/// others (the commands of the type and of the modules, «Скасувати проведення»)
/// are the first entries of the menu, each with its button's identifier
/// (`action:<id>`), as any action without a button. «Друк» with its forms is an
/// entry there too ([withPrint]).
///
/// The menu's content comes from the server after the form does (the kinds of
/// «Ввести на підставі», the document's print forms, the XML for the DPS from
/// `regforms`): the menu watches it in its own `Consumer`, so each response
/// rebuilds only the menu, not the whole form.
extension _DocumentMoreMenu on _DocumentFormPageState {
  Widget _moreMenu(
    DocumentFormContext form,
    List<AppAction> actions,
    DocumentExtensions extension, {
    bool withPrint = false,
  }) => Consumer(
    builder: (context, ref, _) => _moreMenuOf(
      ref,
      form.withRef(ref),
      actions,
      extension,
      print: withPrint ? _printForms(ref, form.doc, form.meta) : null,
    ),
  );

  Widget _moreMenuOf(
    WidgetRef ref,
    DocumentFormContext form,
    List<AppAction> actions,
    DocumentExtensions extension, {
    List<PrintFormMeta>? print,
  }) {
    final doc = form.doc;
    final meta = form.meta;
    final saved = !doc.isNew;
    final basedOn = _basedOnMenuEntries(ref, form);
    final helpTopic = DocumentHelpTopic(meta.code, module: meta.module);
    AppAction? actionOf(String id) =>
        actions.where((a) => a.id == id).firstOrNull;

    /// Returns an action of the host as an entry of the form, under its key in
    /// the form's menu (`doc-copy`). An unavailable action is disabled, with
    /// the server's reason under its label.
    ActionMenuEntry command(
      String id,
      IconData icon,
      String key, {
      bool dividerBefore = false,
    }) {
      final a = actionOf(id);
      return ActionMenuEntry(
        id: key,
        label: a?.label ?? '',
        shortcut: a?.shortcut,
        icon: icon,
        onPressed: a != null && a.enabled ? () => _run(id) : null,
        disabledReason: a == null || a.enabled ? null : a.disabledReason,
        dividerBefore: dividerBefore,
      );
    }

    // «Скасувати проведення» of a draft: an entry here, not a button.
    final unpostInMenu = !doc.isPosted && actionOf(_Ids.unpost) != null;
    final printAction = actionOf(_Ids.print);
    final printForms = print == null
        ? const <PrintFormMeta>[]
        : PrintButton.entriesOf(print);
    final markDeletion = actionOf(_Ids.markDeletion) != null;
    final copy = actionOf(_Ids.copy) != null;
    final basedOnKey = actionOf(_Ids.basedOn) != null;

    // The actions the entries of the form are the target of
    // (`ActionTarget`): «⋮» does not repeat them among the actions without
    // a button.
    final targets = {
      if (markDeletion) _Ids.markDeletion,
      if (copy) _Ids.copy,
      if (unpostInMenu) _Ids.unpost,
      // Alt+B: the entry «Ввести на підставі» below (on a phone, its only
      // target; elsewhere the button «На підставі ▾» too)
      if (basedOnKey) _Ids.basedOn,
      if (printAction != null && print != null) ...{_Ids.print, _Ids.printSave},
      // A second key of «Провести» / «Записати», not a separate command.
      for (final id in _Ids.keysOnly)
        if (actionOf(id) != null) id,
    };

    // The group of the document commands. It has a line above it that separates
    // it from «Друк» and from the buttons that a phone moves here.
    final commands = <ActionMenuEntry>[
      if (markDeletion)
        command(_Ids.markDeletion, Icons.delete_outline, 'doc-mark-deleted'),
      if (copy) command(_Ids.copy, Icons.copy_outlined, 'doc-copy'),
      // «Внутрішній №» is read-only in the form: it changes here
      _changeNumberEntry(form, actionOf(_Ids.edit)),
      if (unpostInMenu) command(_Ids.unpost, Icons.undo, 'doc-unpost'),
      ActionMenuEntry(
        id: 'doc-based-on',
        label: basedOn.isEmpty
            ? 'Ввести на підставі (немає видів)'
            : 'Ввести на підставі',
        shortcut: basedOn.isNotEmpty && basedOnKey ? basedOnShortcut : null,
        icon: Icons.call_split,
        children: basedOn,
      ),
    ];

    final menu = ActionMoreButton(
      cascading: true,
      extra: [
        if (printAction != null && print != null)
          ActionMenuEntry(
            id: 'doc-print',
            label: printAction.label,
            icon: Icons.print_outlined,
            children: [
              for (final f in printForms)
                ActionMenuEntry(
                  id: 'doc-print-form-${f.code}-${f.language}',
                  label: PrintButton.entryLabel(f),
                  icon: Icons.picture_as_pdf_outlined,
                  onPressed: printAction.enabled && !form.editor.busy
                      ? () => unawaited(_print(f))
                      : null,
                ),
            ],
          ),
        for (final (i, c) in commands.indexed) i == 0 ? _withLineAbove(c) : c,
        for (final m in extension.menu(form))
          ActionMenuEntry(
            id: m.id,
            label: m.label,
            icon: m.icon,
            onPressed: m.onPressed,
          ),
        // The name and the number with the date, for a letter or a note;
        // the « *» of unsaved changes is not a part of them.
        ActionMenuEntry(
          id: 'doc-copy-title',
          label: PageFrame.copyTitleLabel,
          icon: Icons.content_copy,
          dividerBefore: true,
          onPressed: () => unawaited(PageFrame.copy(context, meta.label)),
        ),
        ActionMenuEntry(
          id: 'doc-copy-number',
          label: _copyNumberLabel,
          icon: Icons.content_copy,
          onPressed: saved
              ? () => unawaited(PageFrame.copy(context, _numberAndDate(doc)))
              : null,
          disabledReason: saved ? null : _numberOnSave,
        ),
        ActionMenuEntry(
          id: 'doc-help',
          label: 'Довідка про документ',
          shortcut: _helpKey,
          icon: Icons.help_outline,
          dividerBefore: true,
          onPressed: () => context.go(
            helpLocationFor(
              ref.read(helpIndexProvider).value,
              helpTopic,
              section: ref.read(lastSectionProvider),
            ),
          ),
        ),
        for (final (i, (key, tab, icon, label, shortcut)) in _panelMenu.indexed)
          ActionMenuEntry(
            id: 'open-panel-$key',
            label: label,
            shortcut: shortcut,
            icon: icon,
            dividerBefore: i == 0,
            onPressed: saved || tab == PanelTabs.gl
                ? () => _openPanelTab(tab)
                : null,
          ),
      ],
    );
    // The place where Alt+B opens the kinds on a phone (no button there).
    return KeyedSubtree(
      key: _moreAnchor,
      child: ActionTarget(ids: targets, child: menu),
    );
  }

  /// The kinds of «Ввести на підставі» as menu entries; the submenu of «⋮» and
  /// the menu of «На підставі ▾» (Alt+B) are the same list. [ref] belongs to
  /// the menu or button that shows them (a `Consumer`), so the server's
  /// response rebuilds only that part, not the whole form. With [listen]
  /// `false` they are read once (Alt+B on a phone).
  List<ActionMenuEntry> _basedOnMenuEntries(
    WidgetRef ref,
    DocumentFormContext form, {
    bool listen = true,
  }) {
    final doc = form.doc;
    final saved = !doc.isNew;
    return [
      for (final o in _basedOnEntries(
        ref,
        doc,
        form.meta,
        form.editor.revision,
        listen: listen,
      ))
        ActionMenuEntry(
          id: 'based-on-${o.type}',
          label: o.label,
          // An unavailable kind can be chosen: it says why, and offers
          // the right document instead.
          icon: o.available ? null : Icons.info_outline,
          hint: o.reason,
          // The model has no command «на підставі»: the source must be
          // stored first.
          onPressed: saved ? () => unawaited(_enterBasedOn(o)) : null,
        ),
    ];
  }

  /// «Змінити номер» is available for a saved document whose «Записати» is
  /// available (the right to change it, an open period). A new document has no
  /// number yet, and a read-only form says why, as «Записати» does.
  ActionMenuEntry _changeNumberEntry(
    DocumentFormContext form,
    AppAction? edit,
  ) {
    final doc = form.doc;
    final String? reason;
    if (doc.isNew) {
      reason = _numberOnSave;
    } else if (edit == null) {
      reason = 'Документ цього виду не змінюється';
    } else if (!edit.enabled || form.readOnly) {
      reason =
          edit.disabledReason ??
          doc.fieldStates.stateOf('').hint ??
          'Документ не можна змінити';
    } else {
      reason = null;
    }
    return ActionMenuEntry(
      id: 'doc-number-set',
      label: 'Змінити номер',
      icon: Icons.pin_outlined,
      onPressed: reason == null && !form.editor.busy
          ? () => unawaited(_changeNumber())
          : null,
      disabledReason: reason,
      hint: reason == null
          ? 'Номер паперового оригіналу, складеного раніше (журнал КО-3)'
          : null,
    );
  }

  /// [entry] with a line above it: drawn only after other entries.
  static ActionMenuEntry _withLineAbove(ActionMenuEntry entry) =>
      ActionMenuEntry(
        id: entry.id,
        label: entry.label,
        icon: entry.icon,
        onPressed: entry.onPressed,
        disabledReason: entry.disabledReason,
        hint: entry.hint,
        dividerBefore: true,
        children: entry.children,
      );

  /// The entries of «Ввести на підставі»: the server's options for the saved
  /// document. While they load, for a new document or with an older server,
  /// this is the static list of the types that name this one in `basedOn`.
  List<BasedOnOption> _basedOnEntries(
    WidgetRef ref,
    Document doc,
    DocumentTypeMeta meta,
    int revision, {
    bool listen = true,
  }) {
    final id = doc.id;
    if (!doc.isNew && id != null) {
      final provider = basedOnOptionsProvider((id: id, revision: revision));
      final options = (listen ? ref.watch(provider) : ref.read(provider)).value;
      if (options != null) return options;
    }
    return _basedOnStatic(ref, meta, listen: listen);
  }

  /// The static kinds of «Ввести на підставі»: the types that name [meta] in
  /// `basedOn`. The server's options for a document are a subset of them (those
  /// the user may read, `doc.basedOn.options`).
  static List<BasedOnOption> _basedOnStatic(
    WidgetRef ref,
    DocumentTypeMeta meta, {
    bool listen = true,
  }) => [
    for (final t
        in (listen
                    ? ref.watch(documentTypesProvider)
                    : ref.read(documentTypesProvider))
                .value ??
            const <DocumentTypeMeta>[])
      if (t.basedOn.contains(meta.code))
        BasedOnOption(type: t.code, label: t.label),
  ];
}
