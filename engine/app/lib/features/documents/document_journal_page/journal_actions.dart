part of 'document_journal_page.dart';

/// The commands of the journal: «Створити» (Ins), «Відкрити» (Enter, F2, a
/// double click), «Скопіювати» (F9), «Позначити на вилучення» (Del; on a marked
/// row it removes the mark), «Провести» (Ctrl+Enter), «Скасувати проведення»,
/// «Друк» (Ctrl+P), «Зберегти PDF» on the web (Ctrl+Alt+P), «Перепровести за
/// період…» and «Оновити» (Ctrl+Shift+F5).
///
/// A row's commands are built from the `actions` of its type
/// ([AppAction.fromCommand]: the label, the hint, whether the command is
/// destructive and its question). Whether they can run, and why not, comes from
/// the row's `availableActions` (`doc.list`). The document name is added to the
/// server's question when the question lacks it; with an older server without
/// `actions`, the journal asks its own questions.
///
/// A command that opens a form does not wait for the form to close, so the
/// journal behind it stays free; [_openForm] puts the cursor on the document
/// afterwards.
extension _JournalActions on _DocumentJournalPageState {
  List<AppAction> _actions(DocListItem? row, List<DocumentTypeMeta> types) {
    // The commands of the journal as a whole (`doc.list`): «Створити» and
    // «Скопіювати» of one type without the right to create, «Перепровести
    // за період…» without its right — each says why.
    final list = _rows?.actions ?? AvailableActions.unknown;
    final meta = row == null
        ? null
        : types.where((t) => t.code == row.type).firstOrNull;

    /// Builds the row command [id] from its [CommandMeta], or with [label] if
    /// there is none (an older server, a test). [missing] is why a type without
    /// the command cannot run it. A [destructive] command is red and asks in
    /// its `run` ([_asks]): the question is about the row under the cursor at
    /// the moment of the key press, even in the same frame as the arrow key
    /// that moved the cursor.
    AppAction command(
      String id, {
      required String label,
      required Future<String?> Function() run,
      SingleActivator? shortcut,
      String? missing,
      bool destructive = false,
    }) {
      final cmd = meta?.action(id);
      // An older server (or a test) without `actions`: the type has them all.
      final absent = meta != null && meta.actions.isNotEmpty && cmd == null;
      final available = row?.availableActions.over(list);
      if (cmd != null && row != null) {
        final a = AppAction.fromCommand(
          cmd,
          available: available,
          shortcut: shortcut,
          run: run,
        );
        // The command's `run` asks its question, naming the document.
        return AppAction(
          id: a.id,
          label: a.label,
          run: a.run,
          shortcut: a.shortcut,
          enabled: a.enabled,
          disabledReason: a.disabledReason,
          hint: a.hint,
          destructive: a.destructive,
        );
      }
      return AppAction(
        id: id,
        label: label,
        shortcut: shortcut,
        enabled: row != null && !absent && (available?.isEnabled(id) ?? true),
        disabledReason: row == null
            ? null
            : absent
            ? missing
            : available?.reasonOf(id),
        destructive: destructive,
        run: run,
      );
    }

    final typeLabel = meta?.label ?? row?.typeLabel ?? '';
    // In a journal of one service type (`month_closing`) the server creates the
    // documents, and «Створити» says so. The type picker of «Усі документи»,
    // Ctrl+K and the section pages leave such types out.
    final shown = _type == null
        ? null
        : types.where((t) => t.code == _type).firstOrNull;
    final service = shown != null && !shown.editable;
    final print = command(
      'print',
      label: 'Друк',
      shortcut: AppCommands.print,
      missing: 'Для документів виду «$typeLabel» немає друкованих форм',
      run: () => _print(),
    );
    return [
      AppAction(
        id: 'create',
        label: 'Створити',
        icon: DsIcons.add,
        shortcut: AppCommands.create,
        primary: true,
        enabled: !service && list.isEnabled('create'),
        disabledReason: service
            ? 'Документ «${shown.label}» створюється автоматично'
            : list.reasonOf('create'),
        run: _create,
      ),
      // Adds the module commands for this type (`documentJournal`), such as the
      // import of incoming tax invoices in their journal.
      if (_type case final type?)
        for (final c in journalCommandsOf(
          ref.read(activeModulesProvider),
          type,
        ))
          AppAction(
            id: c.id,
            label: c.label,
            hint: c.hint,
            run: () async {
              GoRouter.of(context).go(c.location);
              return null;
            },
          ),
      AppAction(
        id: 'open',
        label: 'Відкрити',
        shortcut: AppCommands.open,
        enabled: row != null,
        run: _open,
      ),
      command(
        'copy',
        label: 'Скопіювати',
        shortcut: AppCommands.copy,
        missing: 'Документи виду «$typeLabel» не копіюються',
        run: _copy,
      ),
      command(
        'markDeletion',
        label: 'Позначити на вилучення',
        shortcut: AppCommands.markDeletion,
        missing: 'Документи виду «$typeLabel» не позначаються на вилучення',
        destructive: true,
        run: _toggleDeletion,
      ),
      command(
        'post',
        label: 'Провести',
        shortcut: AppCommands.submit,
        missing: 'Документи виду «$typeLabel» не проводяться',
        run: _post,
      ),
      command(
        'unpost',
        label: 'Скасувати проведення',
        missing: 'Документи виду «$typeLabel» не проводяться',
        destructive: true,
        run: _unpost,
      ),
      print,
      // On the web, saves the same print as a file under its name. This action
      // is only a key binding: the menu «Друк ▾» already has the entry.
      if (offerPdfSave)
        AppAction(
          id: 'print-save',
          label: 'Зберегти PDF',
          shortcut: AppCommands.savePdf,
          enabled: print.enabled,
          disabledReason: print.disabledReason,
          run: () => PrintIntent.saving(() => _print()),
        ),
      // The server decides whether it may run, for a journal of any types
      // (`repost` among the commands of `doc.list`, a special right).
      AppAction(
        id: 'repost',
        label: 'Перепровести за період…',
        enabled: list.isEnabled('repost'),
        disabledReason: list.reasonOf('repost'),
        run: _repost,
      ),
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        shortcut: AppCommands.refresh,
        run: () async {
          await _reload();
          return null;
        },
      ),
    ];
  }

  /// «Реалізація товарів і послуг РН-000012 від 15.03.2026».
  static String _name(DocListItem d) =>
      '${d.typeLabel} ${d.number} від ${Fmt.date(d.date)}';

  /// Asks for confirmation before the command [id] on [row]. It uses the
  /// server's question (`CommandMeta.confirm`, as the document form does),
  /// adding the document name when the question lacks it; with an older server
  /// it uses the journal's own question. Marking for deletion asks according to
  /// the state of the document ([deletionMarkQuestion]), as the form does.
  /// `true` means go on.
  Future<bool> _asks(String id, DocListItem row) async {
    final types =
        ref.read(documentTypesProvider).value ?? const <DocumentTypeMeta>[];
    final cmd = types.where((t) => t.code == row.type).firstOrNull?.action(id);
    final name = _name(row);
    final posted = row.status == DocStatus.posted;
    if (id == 'markDeletion') {
      final label = cmd?.label ?? 'Позначити на вилучення';
      return showConfirmDialog(
        context,
        title: '$label?',
        message: deletionMarkQuestion(posted: posted, name: name),
        confirmLabel: label,
        destructive: true,
      );
    }
    final own = (
      label: 'Скасувати проведення',
      question:
          'Документ $name стане чернеткою, його рухи на рахунках '
          'і в регістрах буде скасовано.',
    );
    final server = cmd?.confirm;
    final question = server == null
        ? own.question
        : server.contains(row.number)
        ? server
        : '$server\nДокумент: $name.';
    final label = cmd?.label ?? own.label;
    return showConfirmDialog(
      context,
      title: '$label?',
      message: question,
      confirmLabel: label,
      destructive: true,
    );
  }

  Future<String?> _open() async {
    final item = _current;
    if (item != null) {
      unawaited(_openForm(AppRoutes.document(item.id), fallback: item));
    }
    return null;
  }

  /// «Створити»: creates a document of the journal's type or, in the journal of
  /// all types, of the type chosen in [CreateTypeDialog].
  Future<String?> _create() async {
    var type = _type;
    if (type == null) {
      final types = await ref.read(documentTypesProvider.future);
      if (!mounted) return null;
      List<SectionInfo>? sections;
      try {
        sections = await ref.read(sectionsProvider.future);
      } on Object {
        // Without the sections every type is offered in one list.
      }
      if (!mounted) return null;
      final picked = await showAppDialog<DocumentTypeMeta>(
        context,
        builder: (context) =>
            CreateTypeDialog(groups: createTypeGroups(types, sections)),
      );
      type = picked?.code;
    }
    if (type != null && mounted) {
      unawaited(_openForm(AppRoutes.newDocument(type)));
    }
    return null;
  }

  /// «Скопіювати» (F9): a new draft with the data of the row, dated as a new
  /// document of the working period (as the copy of the form does), opened in
  /// its form.
  Future<String?> _copy() async {
    final item = _current;
    if (item == null) return null;
    final org = await ref.read(activeOrganizationFutureProvider);
    if (!mounted) return null;
    final date = org?.id == null
        ? null
        : (await newDraftDate(ref, org!.id!)).date;
    if (!mounted) return null;
    final copy = await ref.read(apiProvider).docCopy(item.id, date: date);
    if (!mounted) return null;
    unawaited(
      _openForm(
        copy.isNew
            ? AppRoutes.newDocument(copy.type)
            : AppRoutes.document(copy.id!),
        extra: copy,
      ),
    );
    return null;
  }

  /// Runs [action] on the selected document and reloads the rows.
  Future<String?> _onCurrent(
    Future<Object?> Function(String id) action,
    String done,
  ) async {
    final item = _current;
    if (item == null) return null;
    await action(item.id);
    if (mounted) await _reloadMarking(item.id);
    return done;
  }

  /// Reloads the rows after a journal command changed the document [id]. Its
  /// row carries the «just changed» mark and stays under the cursor, unless it
  /// no longer fits a filter and has dropped out.
  Future<void> _reloadMarking(String id) async {
    if (!await _reload() || !mounted) return;
    final i = _items.indexWhere((d) => d.id == id);
    if (i < 0) return;
    await WidgetsBinding.instance.endOfFrame;
    if (mounted) _tableKey.currentState?.reveal(i);
  }

  /// Posts the selected document; its warnings go into the snack bar.
  Future<String?> _post() async {
    final item = _current;
    if (item == null) return null;
    final posted = await ref.read(apiProvider).docPost(item.id);
    if (!mounted) return null;
    await _reloadMarking(item.id);
    if (mounted) showPostedSnack(context, posted);
    return null;
  }

  /// «Скасувати проведення»: asks first if the document is posted.
  Future<String?> _unpost() async {
    final item = _current;
    if (item == null) return null;
    if (item.status == DocStatus.posted && !await _asks('unpost', item)) {
      return null;
    }
    // Does nothing if the journal was closed while the question was open.
    if (!mounted) return null;
    return _onCurrent(
      (id) => ref.read(apiProvider).docUnpost(id),
      'Проведення скасовано',
    );
  }

  /// Del: asks, then sets the deletion mark (the server unposts a posted
  /// document), or removes the mark without asking.
  Future<String?> _toggleDeletion() async {
    final item = _current;
    if (item == null) return null;
    final mark = !item.deletionMark;
    if (mark && !await _asks('markDeletion', item)) return null;
    if (!mounted) return null;
    return _onCurrent(
      (id) => ref.read(apiProvider).docMarkDeleted(id, mark),
      mark ? 'Документ позначено на вилучення' : 'Позначку на вилучення знято',
    );
  }

  /// Print forms of the selected document: those that apply to it
  /// (`print.form.list {docId}`), the forms of its type until they are known.
  List<PrintFormMeta> _formsOf(DocListItem? item, {bool watch = false}) {
    if (item == null) return const [];
    final types =
        ref.read(documentTypesProvider).value ?? const <DocumentTypeMeta>[];
    final ofType =
        types.where((t) => t.code == item.type).firstOrNull?.printForms ??
        const <PrintFormMeta>[];
    if (ofType.isEmpty) return ofType;
    final provider = documentPrintFormsProvider((item.id, 0));
    final forms = (watch ? ref.watch(provider) : ref.read(provider)).value;
    return forms == null || forms.isEmpty ? ofType : forms;
  }

  /// Ctrl+P, «Друк»: prints the selected document with [form] (`null`: the
  /// default form of its type).
  Future<String?> _print([PrintFormMeta? form]) async {
    final item = _current;
    if (item == null) return null;
    if (_formsOf(item).isEmpty) {
      return 'Для документів виду «${item.typeLabel}» немає друкованих форм';
    }
    await printTarget(
      DocumentPrint(item.id, form: form?.code, language: form?.language),
    );
    return null;
  }

  /// «Перепровести за період…» for the dates of the journal.
  Future<String?> _repost() async {
    final org = await ref.read(activeOrganizationFutureProvider);
    if (!mounted) return null;
    if (org?.id == null) {
      throw const UserError('Спершу оберіть або створіть організацію');
    }
    await showRepostDialog(
      context,
      org: org!.id!,
      from: _from,
      to: _to,
      numbers: {for (final d in _items) d.id: repostTitle(d)},
    );
    if (mounted) await _reload();
    return null;
  }
}
