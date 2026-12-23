part of 'document_form_page.dart';

/// «Ввести на підставі».
extension _BasedOnFlow on _DocumentFormPageState {
  /// The client side of «Ввести на підставі» [option]:
  /// 1. if it is unavailable, a dialog shows the reason and, if the server
  ///    names one, the button of the alternative document;
  /// 2. if the source must be posted first, «Провести і створити»;
  /// 3. `doc.new` is called **before** leaving this form, so an error is shown
  ///    over this document and the route does not change;
  /// 4. the new form opens with the received draft (no second `doc.new`).
  ///
  /// For a type that a source normally has only one of ([BasedOnOption.unique]:
  /// a tax invoice), entering it on a source that already has one (not marked
  /// for deletion) first asks «Відкрити …» (main, Enter) or «Створити ще одну».
  /// [duplicateConfirmed] means the user has already chosen to create one in
  /// the dialog of an unavailable entry.
  Future<void> _enterBasedOn(
    BasedOnOption option, {
    bool duplicateConfirmed = false,
  }) async {
    if (!option.available) {
      final alternative = await _explainUnavailable(option);
      if (alternative != null && mounted) {
        await _enterBasedOn(alternative, duplicateConfirmed: true);
      }
      return;
    }
    if (!duplicateConfirmed && option.unique) {
      final source = _editor?.doc;
      final existing = source == null
          ? const <RelatedNode>[]
          : await _existingBasedOn(source, option.type);
      if (!mounted) return;
      if (existing.isNotEmpty &&
          !await _confirmAnotherBasedOn(option, existing)) {
        return;
      }
      if (!mounted) return;
    }
    if (!await _ensureSaved() || !mounted) return;
    final e = _editor!;
    if (option.needsPost && !e.doc!.isPosted) {
      if (!await _confirmPostFirst(option) || !mounted) return;
      await _post();
      if (!mounted || !(e.doc?.isPosted ?? false)) return;
    }
    final source = e.doc!;
    final Document draft;
    try {
      final date = await _basedOnDate(source, option.type);
      if (!mounted) return;
      draft = await ref
          .read(apiProvider)
          .docNew(option.type, source.org, basedOn: source.id, date: date);
    } on Object catch (error) {
      if (mounted) await _showBasedOnError(option, error);
      return;
    }
    if (!mounted) return;
    // When the new document closes, this form re-reads its own state, because
    // its warnings and commands depend on the documents entered on it (the
    // import warning of a receipt disappears once its customs declaration is
    // posted). A form with unsaved edits is recalculated.
    unawaited(
      context
          .push<Object?>(
            AppRoutes.newDocument(option.type, basedOn: source.id),
            extra: draft,
          )
          .then((_) {
            if (mounted && identical(_editor, e)) unawaited(e.refreshStates());
          }),
    );
  }

  /// The date of a document of [type] entered «на підставі» [source]
  /// ([basedOnDraftDate]). A type dated by its base document
  /// ([DocumentTypeMeta.datedByBase]) starts from the date of that document.
  Future<String?> _basedOnDate(Document source, String type) async {
    final draft = _datedByBase(type)
        ? DraftDate(source.date)
        : await _draftDate(source.org);
    // A form that is gone reads nothing more; its caller checks this too.
    if (!mounted) return null;
    String? lock;
    try {
      lock = await ref.read(lockDateProvider(source.org).future);
    } on Object {
      lock = null;
    }
    return basedOnDraftDate(draft.date, source.date, lock);
  }

  bool _datedByBase(String code) {
    for (final t
        in ref.read(documentTypesProvider).value ??
            const <DocumentTypeMeta>[]) {
      if (t.code == code) return t.datedByBase;
    }
    return false;
  }

  String _typeLabel(String code) {
    for (final t
        in ref.read(documentTypesProvider).value ??
            const <DocumentTypeMeta>[]) {
      if (t.code == code) return t.label;
    }
    return code;
  }

  /// Documents of [type] already entered on [source] (not marked for
  /// deletion), from «Структура підпорядкованості». Empty when it cannot be
  /// read: the dialog then only offers to create one.
  Future<List<RelatedNode>> _existingBasedOn(
    Document source,
    String type,
  ) async {
    final id = source.id;
    if (id == null || source.isNew) return const [];
    try {
      final related = await ref.read(apiProvider).docRelated(id);
      final node = related.find(id);
      final seen = <String>{};
      return [
        for (final c in node?.children ?? const <RelatedNode>[])
          // Counts only documents entered on it, that is, those with the link
          // «на підставі» (the pair may show a more specific kind: a ПН is the
          // tax document of its sale). A document of «За розрахунками» has no
          // link.
          if (c.type == type &&
              !c.deletionMark &&
              (c.link?.has(LinkKind.basedOn) ?? false) &&
              seen.add(c.id))
            c,
      ];
    } on Object {
      return const [];
    }
  }

  /// Asks about creating [option] on a source that already has [existing]
  /// documents of this type. Returns `true` to create another one; opening an
  /// existing one (the main button, Enter) or closing returns `false`. The
  /// server's [BasedOnOption.hint] for the type says why there is one document
  /// per source: a second ПН on the same first event doubles the tax liability
  /// (п. 201.1 ПКУ), and a second registration of the supplier's ПН doubles the
  /// tax credit (п. 198.6 ПКУ). Payments, returns and other documents are
  /// legitimately entered many times on one source (partial payment), so the
  /// server does not mark them.
  Future<bool> _confirmAnotherBasedOn(
    BasedOnOption option,
    List<RelatedNode> existing,
  ) async {
    final source = _editor?.doc;
    final sourceName = source == null
        ? 'цього документа'
        : '«${[_typeLabel(source.type), ?source.number].join(' ')}»';
    String numberOf(RelatedNode n) =>
        n.number.isEmpty ? option.label : n.number;
    String dated(RelatedNode n) =>
        n.date.isEmpty ? numberOf(n) : '${numberOf(n)} від ${Fmt.date(n.date)}';
    final choice = await showAppDialog<Object>(
      context,
      builder: (context) => AppDialog(
        key: const Key('based-on-duplicate'),
        title: option.label,
        dismiss: DialogDismiss.close,
        dismissKey: const Key('based-on-close'),
        actions: [
          TextButton(
            key: const Key('based-on-create-another'),
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Створити ще одну'),
          ),
          for (final n in existing.skip(1))
            OutlinedButton(
              key: Key('based-on-open-${n.id}'),
              onPressed: () => Navigator.of(context).pop(n),
              child: Text('Відкрити ${numberOf(n)}'),
            ),
        ],
        primary: DialogPrimary.button(
          key: Key('based-on-open-${existing.first.id}'),
          autofocus: true,
          onPressed: () => Navigator.of(context).pop(existing.first),
          label: Text('Відкрити ${numberOf(existing.first)}'),
        ),
        child: Text(
          [
            'На підставі $sourceName вже введено: '
                '${existing.map(dated).join(', ')}.',
            ?option.hint,
          ].join('\n\n'),
        ),
      ),
    );
    if (choice is RelatedNode) {
      if (mounted) unawaited(context.push(AppRoutes.document(choice.id)));
      return false;
    }
    return choice == true;
  }

  /// Explains why [option] cannot be entered and returns the alternative the
  /// user chose to create instead. If the alternative already exists on this
  /// document (the supplier's ПН is registered: ВПН-000025), the main button
  /// opens it. «Створити ще одну» is offered only for kinds a source may have
  /// several of: the server rejects a second ПН / ВПН on the same source
  /// (п. 187.1, 198.6, 201.1 ПКУ). An entry rejected because its own document
  /// already exists (the reason names ВПН-000025) opens that one.
  Future<BasedOnOption?> _explainUnavailable(BasedOnOption option) async {
    final alt = option.alternative;
    final altLabel = alt == null
        ? null
        : (option.alternativeLabel ?? _typeLabel(alt));
    final openType = alt ?? (option.unique ? option.type : null);
    final source = _editor?.doc;
    final existing = openType == null || source == null
        ? const <RelatedNode>[]
        : await _existingBasedOn(source, openType);
    if (!mounted) return null;
    final another =
        alt != null && existing.isNotEmpty && !option.alternativeUnique;
    String numberOf(RelatedNode n) =>
        n.number.isEmpty ? (altLabel ?? option.label) : n.number;
    final choice = await showAppDialog<Object>(
      context,
      builder: (context) => AppDialog(
        key: const Key('based-on-unavailable'),
        title: option.label,
        dismiss: DialogDismiss.close,
        dismissKey: const Key('based-on-close'),
        actions: [
          if (another)
            TextButton(
              key: const Key('based-on-alternative'),
              onPressed: () => Navigator.of(context).pop(true),
              child: const Text('Створити ще одну'),
            ),
          for (final n in existing.skip(1))
            OutlinedButton(
              key: Key('based-on-open-${n.id}'),
              onPressed: () => Navigator.of(context).pop(n),
              child: Text('Відкрити ${numberOf(n)}'),
            ),
        ],
        primary: existing.isNotEmpty
            ? DialogPrimary.button(
                key: Key('based-on-open-${existing.first.id}'),
                autofocus: true,
                onPressed: () => Navigator.of(context).pop(existing.first),
                label: Text('Відкрити ${numberOf(existing.first)}'),
              )
            : alt != null
            ? DialogPrimary.button(
                key: const Key('based-on-alternative'),
                autofocus: true,
                onPressed: () => Navigator.of(context).pop(true),
                label: Text('Створити «$altLabel»'),
              )
            : null,
        child: Text(
          option.reason ??
              'Документ «${option.label}» не можна ввести на підставі '
                  'цього документа.',
        ),
      ),
    );
    if (choice is RelatedNode) {
      if (mounted) unawaited(context.push(AppRoutes.document(choice.id)));
      return null;
    }
    if (choice != true || alt == null) return null;
    return BasedOnOption(type: alt, label: altLabel!);
  }

  Future<bool> _confirmPostFirst(BasedOnOption option) {
    return showConfirmDialog(
      context,
      key: const Key('based-on-needs-post'),
      title: 'Документ не проведено',
      message: [
        ?option.reason,
        'Провести документ і створити «${option.label}»?',
      ].join('\n\n'),
      confirmLabel: 'Провести і створити',
      confirmKey: const Key('based-on-post-and-create'),
    );
  }

  Future<void> _showBasedOnError(BasedOnOption option, Object error) =>
      showAppDialog<void>(
        context,
        builder: (context) => AppDialog(
          key: const Key('based-on-error'),
          title: 'Не вдалося створити «${option.label}»',
          dismiss: DialogDismiss.close,
          child: ErrorPanel(error: error, compact: true),
        ),
      );
}
