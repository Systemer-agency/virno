part of 'document_form_page.dart';

/// Leaving the form: the question about unsaved changes, close and F5. Every
/// exit goes one way: the form's own close («←», Esc, Ctrl+Enter after posting)
/// and the route's `onExit` ([LeaveGuards]: the browser «Назад», the side menu,
/// Ctrl+K, Alt+digit, links) call [_confirmLeave], which shows
/// [showUnsavedChangesDialog]. There is one question at a time
/// ([LeaveQuestion]): a navigation that arrives while it is open (an address
/// typed in the browser, «Назад») waits for its answer instead of leaving the
/// question over the next page.
extension _DocumentLeave on _DocumentFormPageState {
  /// Returns whether the form may close. With unsaved changes it asks «Записати
  /// й закрити» / «Закрити без запису» / «Продовжити редагування», as BAS does
  /// (Так / Ні / Скасувати). It is synchronous if there is nothing to ask.
  FutureOr<bool> _confirmLeave() {
    if (_leaving) return true;
    final e = _editor;
    if (e == null || e.meta.system) return true;
    if (!_commitPendingEdits()) return false;
    if (!e.dirty || !mounted) return true;
    return _leaveQuestion.ask(() => _askLeave(e));
  }

  /// `GoRoute.onExit` of the form's route ([LeaveGuards]). While «Закрити
  /// документ?» is open, the navigation gets the answer to that dialog
  /// ([_confirmLeave]).
  FutureOr<bool> _onRouteExit() {
    if (_closing) {
      // The form's own close: already agreed.
      _closing = false;
      return _left(true);
    }
    _dropStaleLeave();
    final answer = _confirmLeave();
    if (answer is bool) return _left(answer);
    return answer.then(_left);
  }

  bool _left(bool leave) {
    if (leave) {
      _leaving = true;
      _unloadGuard.active = false;
    }
    return leave;
  }

  /// Forgets a consent to leave that no navigation used. go_router asks the
  /// `onExit` of every page that a navigation leaves, the deepest first, so a
  /// page below (a card with its own changes) may cancel the navigation after
  /// this form agreed. The form stays on screen, and closing it must ask again.
  void _dropStaleLeave() {
    if (!_leaving) return;
    _leaving = false;
    final e = _editor;
    _unloadGuard.active = e != null && e.dirty && !e.meta.system;
  }

  Future<bool> _askLeave(DocumentEditor e) async {
    final doc = e.doc!;
    final canSave = doc.availableActions.isEnabled(_Ids.edit);
    final name =
        '${e.meta.label} ${doc.number ?? '(новий)'} від ${Fmt.date(doc.date)}';
    final choice = await showUnsavedChangesDialog(
      context,
      title: 'Закрити документ?',
      message:
          'Зміни в документі «$name» не записано. '
          'Якщо закрити без запису, їх буде втрачено.',
      canSave: canSave,
      keyPrefix: 'doc-leave',
    );
    if (!mounted) return false;
    switch (choice) {
      case UnsavedChoice.discard:
        return true;
      case UnsavedChoice.save:
        // The editor shows why a save failed; the form then stays open.
        final saved = await e.save();
        if (saved == null || saved.isNew || !mounted) return false;
        showInfoSnack(context, 'Документ записано');
        return true;
      case null:
        return false;
    }
  }

  Future<void> _close() async {
    if (_closing || _leaveQuestion.isOpen) return;
    _dropStaleLeave();
    final agreed = await _confirmLeave();
    // A navigation came while the question was open (the browser «Назад»,
    // an address): it took the answer and leaves the form itself.
    if (_leaveQuestion.takeJoined() || !agreed || !mounted) return;
    _closing = true;
    _leaving = true;
    final e = _editor;
    _unloadGuard.active = false;
    // The journal that opened the form selects the saved document; an unsaved
    // draft is not handed back. After the first save of a new document the
    // route is replaced and go_router never completes the original `push`, so
    // the journal also reads it from [closedDocumentProvider].
    final doc = e?.doc;
    final saved = doc == null || doc.isNew ? null : doc;
    ref.read(closedDocumentProvider.notifier).report(saved);
    // If the form was opened over a page, go back to it. If it was opened
    // directly (by its address, Ctrl+K or a reload, where go_router built the
    // bare `/documents` under it), go to the journal of its kind.
    if (context.canPop() && PageBack.isPushed(context)) {
      context.pop(saved);
    } else {
      context.go(AppRoutes.documentJournal(type: e?.meta.code));
    }
  }

  /// F5 in the form: re-reads the document from the server (with a
  /// confirmation when there are unsaved changes) instead of the browser
  /// reloading the page.
  Future<void> _reloadDocument() async {
    final e = _editor;
    final doc = e?.doc;
    if (e == null || doc == null) return;
    if (doc.isNew) {
      showInfoSnack(context, 'Документ ще не записано: перечитувати нічого');
      return;
    }
    if (e.dirty) {
      final ok = await showConfirmDialog(
        context,
        key: const Key('doc-reload-confirm'),
        title: 'Перечитати документ?',
        message:
            'Незаписані зміни буде втрачено, форма покаже записану версію.',
        cancelLabel: 'Продовжити редагування',
        confirmLabel: 'Перечитати',
      );
      if (!ok) return;
    }
    for (final key in _gridKeys.values) {
      key.currentState?.cancelPendingEdit();
    }
    await e.reload();
    if (mounted && e.actionError == null) {
      showInfoSnack(context, 'Документ перечитано');
    }
  }
}
