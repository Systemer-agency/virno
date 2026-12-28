part of 'document_form_page.dart';

/// The first module command of a document form: Alt+F.
const commandShortcut = SingleActivator(LogicalKeyboardKey.keyF, alt: true);

/// Alt+B: «Ввести на підставі», the menu of the kinds of documents entered on
/// this one, under the button «На підставі ▾». BAS has no separate key for it.
/// B stands for «based on» and is free in the form and in the browsers
/// (Alt+letter of the form: `_isFormCommand` of the fields lets it through).
const basedOnShortcut = SingleActivator(LogicalKeyboardKey.keyB, alt: true);

/// The button «На підставі ▾» of each form (its state opens the menu for Alt+B)
/// and the anchor of «⋮», where the menu opens on a phone, which has no such
/// button. The state class is the zone of the form, so these are kept beside
/// it.
final _basedOnButtons = Expando<GlobalKey<EntryMenuButtonState>>();
final _moreAnchors = Expando<GlobalKey>();

/// Ctrl+Shift+D: the postings panel; Alt+Shift+D when a
/// browser keeps it for itself.
const _postingsKey = PrimaryActivator(LogicalKeyboardKey.keyD, shift: true);

/// Ids of the standard commands of a document ([StandardCommand.id]).
abstract final class _Ids {
  static final edit = StandardCommand.edit.id;
  static final post = StandardCommand.post.id;
  static final unpost = StandardCommand.unpost.id;
  static final markDeletion = StandardCommand.markDeletion.id;
  static final copy = StandardCommand.copy.id;
  static final print = StandardCommand.print.id;

  /// «Записати і закрити ▾» of a type that is not posted: Ctrl+Enter.
  static const saveAndClose = 'saveAndClose';

  /// Ctrl+Alt+P (web): «Зберегти PDF» of the default form.
  static const printSave = 'print-save';

  /// «Провести» that keeps the form open: Ctrl+Shift+Enter, or Ctrl+Enter with
  /// «Після проведення лишатися в документі». The server's `post` is then
  /// «Провести і закрити». One of the two is the main part of «Провести ▾», the
  /// other an entry of its menu.
  static const postStay = 'postStay';

  /// A second key of the action that keeps the form open: Ctrl+Shift+Enter when
  /// Ctrl+Enter also runs it, or Ctrl+Enter of a type that is not posted
  /// («Записати») with that setting. It is a key only, never a button or a menu
  /// entry.
  static const stayKey = 'stay-key';
  static const stayMainKey = 'stay-main-key';

  /// The key-only actions ([stayKey], [stayMainKey]).
  static const keysOnly = {stayKey, stayMainKey};

  /// Alt+B: the menu «Ввести на підставі».
  static const basedOn = 'basedOn';
}

/// The commands of a document type as data (`DocumentTypeMeta.actions`).
/// An older server sends none: then the type has the standard commands its
/// metadata allows and its form commands, labelled as the server labels
/// them (backend `platform/meta/actions.rs`).
List<CommandMeta> _commandsOf(DocumentTypeMeta meta) {
  if (meta.actions.isNotEmpty) return meta.actions;
  CommandMeta standard(
    StandardCommand c,
    String label,
    String method, {
    String? confirm,
  }) => CommandMeta(
    id: c.id,
    label: label,
    method: method,
    standard: c,
    destructive: confirm != null,
    confirm: confirm,
  );
  return [
    standard(StandardCommand.copy, 'Скопіювати', 'doc.copy'),
    standard(StandardCommand.edit, 'Записати', 'doc.save'),
    standard(
      StandardCommand.markDeletion,
      'Позначити на вилучення',
      'doc.markDeleted',
      // The question itself depends on the state of the document
      // ([deletionMarkQuestion]); this one only makes the command ask.
      confirm: deletionMarkQuestion(posted: true),
    ),
    if (meta.postable) ...[
      standard(StandardCommand.post, 'Провести', 'doc.post'),
      standard(
        StandardCommand.unpost,
        'Скасувати проведення',
        'doc.unpost',
        confirm: 'Скасувати проведення документа? Його рухи буде вилучено.',
      ),
    ],
    if (meta.printForms.isNotEmpty)
      standard(StandardCommand.print, 'Друк', 'print.document'),
    for (final c in meta.commands)
      CommandMeta(
        id: c.method,
        label: c.label,
        method: c.method,
        needs: c.needs,
        hint: c.hint,
        params: c.params,
      ),
  ];
}

/// The commands of the form. The server decides what they are, their labels,
/// whether they can run now and why not (`meta.actions`,
/// `doc.availableActions`); the form gives the keys and does the work.
extension _DocumentActions on _DocumentFormPageState {
  /// The actions of the form in title bar order: the module commands, the
  /// extension's, «Записати» (an entry in the menu of the main button),
  /// «Провести ▾» / «Записати і закрити ▾»; then those of «⋮» (the first is
  /// «Скасувати проведення») and «Друк».
  List<AppAction> _actions(
    DocumentFormContext form,
    DocumentExtensions extension,
  ) {
    final meta = form.meta;
    final available = form.doc.availableActions;
    final commands = _commandsOf(meta);
    CommandMeta? std(String id) =>
        commands.where((c) => c.id == id && c.isStandard).firstOrNull;
    AppAction command(
      CommandMeta c, {
      required Future<String?> Function() run,
      SingleActivator? shortcut,
      bool primary = false,
    }) => AppAction.fromCommand(
      c,
      available: available,
      shortcut: shortcut,
      primary: primary,
      run: run,
    );

    // Ctrl+Enter keeps the form open too (Налаштування → Інтерфейс)
    final stay = ref.watch(
      interfacePrefsProvider.select((p) => p.stayAfterPost),
    );
    final whole = form.doc.fieldStates.stateOf('');
    final module = [
      for (final c in commands)
        if (!c.isStandard && c.scope == CommandScope.item) c,
    ];
    final edit = std(_Ids.edit);
    final post = std(_Ids.post);
    final unpost = std(_Ids.unpost);
    final mark = std(_Ids.markDeletion);
    final copy = std(_Ids.copy);
    final print = std(_Ids.print);
    // Checks whether the form has «Ввести на підставі» at all, by the static
    // kinds of its type, not by the server's options for this document. The
    // page does not watch those (the button and «⋮» do, each in its
    // `Consumer`).
    final basedOn = _DocumentMoreMenu._basedOnStatic(
      ref,
      meta,
      listen: false,
    ).isNotEmpty;
    return [
      for (final (i, c) in module.indexed)
        AppAction(
          id: c.id,
          label: c.label,
          icon: DsIcons.listAdd,
          shortcut: i == 0 ? commandShortcut : null,
          hint: c.hint,
          // A read-only form (a closed period, a service document) is not
          // filled by a command either; the server does not say so yet.
          enabled: available.isEnabled(c.id) && !form.readOnly,
          disabledReason:
              available.reasonOf(c.id) ??
              (form.readOnly
                  ? whole.hint ?? available.reasonOf(_Ids.edit)
                  : null),
          run: () => _runCommand(c),
        ),
      ...extension.actions(form),
      // Goes into the menu of «Провести ▾» / «Записати і закрити ▾».
      if (edit != null)
        AppAction.fromCommand(
          edit,
          available: available,
          shortcut: AppCommands.save,
          run: _save,
        ),
      ..._postActions(form, post: post, edit: edit, stay: stay),
      if (unpost != null) command(unpost, run: _unpost),
      if (mark != null)
        form.doc.deletionMark
            // The command clears the mark of a marked document: nothing is
            // lost, so nothing is asked (the server labels it as marking).
            ? AppAction(
                id: mark.id,
                label: 'Зняти позначку на вилучення',
                enabled: available.isEnabled(mark.id),
                disabledReason: available.reasonOf(mark.id),
                run: _toggleDeletion,
              )
            // The question says what marking does to this very document:
            // a draft has no posting to cancel ([deletionMarkQuestion]).
            : AppAction.fromCommand(
                mark,
                available: available,
                confirm: deletionMarkQuestion(posted: form.doc.isPosted),
                run: _toggleDeletion,
              ),
      if (copy != null) command(copy, run: _copy),
      if (print != null)
        command(print, shortcut: AppCommands.print, run: () => _print()),
      // On the web, the same print saved as a file under its name is a key only
      // (the menu «Друк ▾» has the entry).
      if (print != null && offerPdfSave)
        AppAction(
          id: _Ids.printSave,
          label: 'Зберегти PDF',
          shortcut: AppCommands.savePdf,
          enabled: available.isEnabled(print.id),
          disabledReason: available.reasonOf(print.id),
          run: () => PrintIntent.saving(() => _print()),
        ),
      // «Ввести на підставі»: the button «На підставі ▾» and Alt+B open the
      // menu of the kinds; the host is not busy while it is open
      if (basedOn)
        AppAction(
          id: _Ids.basedOn,
          label: 'Ввести на підставі',
          icon: DsIcons.basedOn,
          shortcut: basedOnShortcut,
          enabled: !form.doc.isNew,
          disabledReason: form.doc.isNew ? _basedOnUnsaved : null,
          run: () async {
            unawaited(_openBasedOn(form));
            return null;
          },
        ),
    ];
  }

  /// The one main button of the form and its menu:
  /// * for a type that is posted, «Провести ▾». Its main part runs «Провести і
  ///   закрити» (Ctrl+Enter) or, with [stay] («Після проведення лишатися в
  ///   документі»), «Провести», which keeps the form open with its postings
  ///   (Ctrl+Enter, and Ctrl+Shift+Enter as always). The menu names both
  ///   variants (the one the main part runs in bold, with its key) and
  ///   «Записати» (Ctrl+S). Without [stay] «Провести» is Ctrl+Shift+Enter; with
  ///   it «Провести і закрити» has no key;
  /// * for a type that is not posted, «Записати і закрити ▾» (Ctrl+Enter) with
  ///   «Записати» (Ctrl+S) in its menu. Ctrl+Shift+Enter saves and keeps the
  ///   form open as Ctrl+S does; with [stay] Ctrl+Enter does too, and «Записати
  ///   і закрити» then has no key.
  ///
  /// The button is filled only while there is work for it: a posted document,
  /// or a saved one of a type that is not posted, with no changes has nothing to
  /// post or save, and its button is outlined ([AppAction.quiet]).
  ///
  /// Both are the server's `post` / `edit`, available as the server says.
  List<AppAction> _postActions(
    DocumentFormContext form, {
    required CommandMeta? post,
    required CommandMeta? edit,
    required bool stay,
  }) {
    final available = form.doc.availableActions;
    final unchanged = !form.editor.dirty;
    final quiet = post != null
        ? form.doc.isPosted && unchanged
        : !form.doc.isNew && unchanged;
    AppAction like(
      CommandMeta c,
      String id,
      String label, {
      required Future<String?> Function() run,
      SingleActivator? shortcut,
      bool primary = false,
      List<String> menu = const [],
      String? buttonLabel,
    }) => AppAction(
      id: id,
      label: label,
      run: run,
      shortcut: shortcut,
      primary: primary,
      quiet: quiet,
      menu: menu,
      buttonLabel: buttonLabel,
      enabled: available.isEnabled(c.id),
      disabledReason: available.reasonOf(c.id),
      hint: _withoutKey(c.hint),
      destructive: c.destructive,
      confirm: c.confirm,
    );
    // «Записати» unavailable for the reason of the whole form is not
    // offered at all ([_buttonIds])
    final save =
        edit != null &&
            !_hiddenByForm(
              form,
              enabled: available.isEnabled(edit.id),
              reason: available.reasonOf(edit.id),
            )
        ? edit.id
        : null;
    if (post != null) {
      // Lists the variants of «Провести ▾» in one order, whichever is the main
      // one.
      final menu = [post.id, _Ids.postStay, ?save];
      return [
        like(
          post,
          _Ids.postStay,
          post.label,
          shortcut: stay ? AppCommands.submit : AppCommands.submitAndStay,
          primary: stay,
          menu: stay ? menu : const [],
          run: _postAndStay,
        ),
        like(
          post,
          post.id,
          '${post.label} і закрити',
          shortcut: stay ? null : AppCommands.submit,
          primary: !stay,
          menu: stay ? const [] : menu,
          // The button reads «Провести ▾»; the menu says which variant it runs.
          buttonLabel: post.label,
          run: _postAndClose,
        ),
        if (stay)
          like(
            post,
            _Ids.stayKey,
            post.label,
            shortcut: AppCommands.submitAndStay,
            run: _postAndStay,
          ),
      ];
    }
    if (edit == null) return const [];
    return [
      like(
        edit,
        _Ids.saveAndClose,
        'Записати і закрити',
        shortcut: stay ? null : AppCommands.submit,
        primary: true,
        menu: [?save],
        run: _saveAndClose,
      ),
      if (stay)
        like(
          edit,
          _Ids.stayMainKey,
          edit.label,
          shortcut: AppCommands.submit,
          run: _save,
        ),
      like(
        edit,
        _Ids.stayKey,
        edit.label,
        shortcut: AppCommands.submitAndStay,
        run: _save,
      ),
    ];
  }

  /// The server's hint without the key it names at the end («Записати рухи
  /// документа (Ctrl+Enter)»). The variants of «Провести ▾» have their own keys
  /// here (Ctrl+Enter, Ctrl+Shift+Enter or none, depending on the setting), and
  /// the button and its menu show them; the server's key would be wrong on all
  /// but one.
  static String? _withoutKey(String? hint) =>
      hint?.replaceFirst(RegExp(r'\s*\((Ctrl|⌘|Shift|Alt)\+[^)]*\)\s*$'), '');

  /// The actions that the modules put beside the rejection and beside
  /// «Провести» («Дії біля місця»), with a copy of what is there, read from the
  /// editor as the form is built and again on press ([Place.actionsOf]). Beside
  /// the rejection they appear while the error banner is shown (not the strip
  /// of a newer version on the server); beside «Провести», on a type that is
  /// posted.
  ({List<PlaceButton> refusal, List<PlaceButton> post}) _placeActions(
    DocumentEditor e,
    ActiveModules modules,
    List<AppAction> own,
  ) {
    RefusalPlace? refusalNow() {
      final doc = e.doc;
      final error = e.actionError;
      final call = e.actionCall;
      if (doc == null || error == null || call == null || e.staleOnServer) {
        return null;
      }
      final rpc = error is RpcException ? error : null;
      return RefusalPlace(
        object: PlaceObjectKind.document,
        type: doc.type,
        id: doc.id,
        method: call.method,
        posting: call.posting,
        code: rpc?.code,
        kind: rpc?.kind,
        // The text of the banner.
        message: describeError(error),
        fields: [for (final m in e.validationErrors.all) RefusalField.of(m)],
        local: isClientValidation(error),
      );
    }

    PostPlace? postNow() {
      final doc = e.doc;
      if (doc == null) return null;
      return PostPlace(
        type: doc.type,
        id: doc.id,
        posted: doc.isPosted,
        unsaved: e.dirty || doc.isNew,
        deletionMark: doc.deletionMark,
        version: doc.version,
      );
    }

    final refusal = Place.refusal.actionsOf(
      modules,
      refusalNow,
      context: context,
      ref: ref,
    );
    final post = own.any((a) => a.id == _Ids.post)
        ? Place.post.actionsOf(modules, postNow, context: context, ref: ref)
        : const <PlaceButton>[];
    return (refusal: refusal, post: post);
  }

  /// Whether the action belongs to a place (`place-…`): the places have their
  /// own buttons ([PlaceActions]), never those of the title bar.
  static bool _isPlace(String id) => id.startsWith('place-');

  /// Why «Ввести на підставі» waits: the server enters a document on a
  /// stored one.
  static const _basedOnUnsaved =
      'Спершу запишіть документ: на підставі вводять записаний';

  /// The button «На підставі ▾» of this form.
  GlobalKey<EntryMenuButtonState> get _basedOnButton =>
      _basedOnButtons[this] ??= GlobalKey(debugLabel: 'based-on-button');

  /// Marks where this form's «⋮» is.
  GlobalKey get _moreAnchor =>
      _moreAnchors[this] ??= GlobalKey(debugLabel: 'more-anchor');

  /// Alt+B: opens the menu of the kinds under the button «На підставі ▾». A
  /// phone has no such button, so there the menu opens under «⋮», where its
  /// entry is.
  Future<void> _openBasedOn(DocumentFormContext form) async {
    final button = _basedOnButton.currentState;
    if (button != null) return button.open();
    final anchor = _moreAnchor.currentContext;
    final box = anchor?.findRenderObject() as RenderBox?;
    if (anchor == null || box == null || !box.hasSize) return;
    // Takes the kinds as «⋮» shows them now (its `Consumer` keeps them). With
    // none there is nothing to open, as «⋮» says «(немає видів)».
    final entries = _basedOnMenuEntries(ref, form, listen: false);
    if (entries.isEmpty) return;
    await showEntryMenu(
      anchor,
      position: entryMenuAnchor(anchor, box),
      entries: entries,
    );
  }

  /// The «На підставі ▾» button of the title bar, the visible target of Alt+B.
  /// When it is unavailable, its tooltip gives the reason.
  Widget _basedOnButtonOf(DocumentFormContext form, List<AppAction> actions) {
    final action = actions.firstWhere((a) => a.id == _Ids.basedOn);
    final tooltip = AppCommands.withKey(context, action.label, basedOnShortcut);
    return ActionTarget(
      ids: {_Ids.basedOn},
      // The server's kinds for this document arrive after the form, and they
      // build only the button. With none (no right to read any kind) there is
      // no button, and «⋮» says «(немає видів)».
      child: Consumer(
        builder: (context, ref, _) {
          final entries = _basedOnMenuEntries(ref, form.withRef(ref));
          if (entries.isEmpty) return const SizedBox.shrink();
          return Padding(
            padding: const EdgeInsetsDirectional.only(end: DsSpace.md),
            child: EntryMenuButton(
              key: _basedOnButton,
              id: 'doc-based-on-button',
              label: 'На підставі',
              icon: DsIcons.basedOn,
              entries: entries,
              tooltip: tooltip,
              disabledReason: action.enabled ? null : action.disabledReason,
            ),
          );
        },
      ),
    );
  }

  /// The ids of the actions shown as buttons of the title bar. The rest are in
  /// «⋮» (or are a key only; «Друк» has its own button) or in the menu of the
  /// main button («Записати», the other variant of «Провести»: `ActionButtons`
  /// leaves out what that menu names). Where an action goes is part of the
  /// form's look, not of its availability (which the server decides):
  /// * «Скасувати проведення» is an entry of «⋮»: it takes back what was done,
  ///   and the bar is for what is to be done;
  /// * of «Провести» and «Провести і закрити», the main one is the button
  ///   «Провести ▾» and the other an entry of its menu;
  /// * «Записати», «Провести», «Записати і закрити»
  ///   that are unavailable for a reason of the whole form, which the strip
  ///   above it states (a closed period, a service document), are not shown at
  ///   all: their keys give the reason in a snack bar (`ActionHost`).
  ///   Unavailable for another reason, they stay, greyed, with the reason in
  ///   the tooltip.
  List<String> _buttonIds(DocumentFormContext form, List<AppAction> actions) {
    bool hiddenByForm(AppAction a) =>
        {
          _Ids.edit,
          _Ids.post,
          _Ids.postStay,
          _Ids.saveAndClose,
        }.contains(a.id) &&
        _hiddenByForm(form, enabled: a.enabled, reason: a.disabledReason);
    return [
      for (final a in actions)
        if (!_inMenu.contains(a.id) &&
            !_isPlace(a.id) &&
            !(_isMain(a.id) && !a.primary) &&
            !hiddenByForm(a))
          a.id,
    ];
  }

  /// Whether a command that saves, unavailable ([enabled] false) for [reason],
  /// is not shown at all: this is so when the reason is that of the whole form,
  /// which the strip above it states (a closed period, a service document).
  static bool _hiddenByForm(
    DocumentFormContext form, {
    required bool enabled,
    required String? reason,
  }) {
    if (enabled) return false;
    final formReason = form.doc.fieldStates.stateOf('').hint;
    return form.meta.system || (formReason != null && reason == formReason);
  }

  /// The actions of the main button: «Провести ▾» runs one of the first
  /// two, «Записати і закрити ▾» the third.
  static bool _isMain(String id) =>
      id == _Ids.post || id == _Ids.postStay || id == _Ids.saveAndClose;

  /// The buttons of the title bar on a phone ([DsBreakpoint.isPhone]): the main
  /// button «Провести ▾» / «Записати і закрити ▾» with its menu, and «Записати»
  /// when the main button is not there (hidden by the reason of the form). The
  /// other buttons (the commands of the type, those of the modules
  /// ([DocumentExtension.actions])) are entries of «⋮» there, for any type, and
  /// so is «Друк».
  static bool _onPhone(AppAction a) =>
      a.id == _Ids.edit || (a.primary && _isMain(a.id));

  /// Actions that are never buttons of the title bar.
  static final _inMenu = {
    _Ids.basedOn,
    _Ids.unpost,
    _Ids.markDeletion,
    _Ids.copy,
    _Ids.print,
    _Ids.printSave,
    ..._Ids.keysOnly,
  };

  /// Runs the action [id] of the form's host: busy, its question, its
  /// snack bar.
  void _run(String id) => unawaited(_hostKey.currentState?.run(id));

  /// Writes an open grid cell edit into the document. `false` when the
  /// typed value is invalid (the cell shows the error): the action stops.
  bool _commitPendingEdits() {
    for (final key in _gridKeys.values) {
      final grid = key.currentState;
      if (grid != null && !grid.commitPendingEdit()) return false;
    }
    return true;
  }

  /// Follows up a save or a post: a version conflict (1005) asks what to do, a
  /// failure puts the focus on the first field with an error, and a saved new
  /// document gets its own address. A post that keeps the form open ([posted])
  /// says «Документ проведено» with the warnings and opens the postings panel.
  Future<void> _afterSave(
    Document? saved,
    String message, {
    bool posted = false,
  }) async {
    if (saved == null && mounted) {
      _focusFirstError();
      // 1005: who changed it, «Порівняти» / «Оновити».
      return showDocumentConflict(context, ref, _editor!);
    }
    if (saved == null || !mounted) return;
    if (posted) {
      showPostedSnack(context, saved);
    } else {
      showInfoSnack(context, message);
    }
    // A new document gets its own address: the form there is a new page,
    // and the keyboard goes back to where it was.
    if (widget.id == null && saved.id != null) {
      // If the form started from an initial body, the page of the saved
      // document carries on the reporting.
      _handedOver = _prepared != null;
      context.replace(
        AppRoutes.document(saved.id!),
        extra: SavedDocumentRoute(
          saved,
          focus: _focusPlace(),
          prepared: _prepared,
          showPostings: posted,
        ),
      );
      return;
    }
    if (posted) _revealPostings();
  }

  /// After a failed save, puts the keyboard on the first place of its errors
  /// ([ErrorStops]): a header field, a cell of a table part (of its grid or its
  /// matrix: its tab opens, and a phone expands the card of the row) or the
  /// banner of an error that no field holds. A version conflict is left to the
  /// dialog.
  void _focusFirstError() {
    _errorAt = null;
    _stepError(forward: true);
  }

  /// «Наступна помилка» (F8, the button of the banner) and «Попередня помилка»
  /// (Shift+F8): steps through the error places of the last save, wrapping
  /// around at the end.
  void _stepError({required bool forward}) {
    final e = _editor;
    if (e == null || e.doc == null || e.actionError == null) return;
    if (e.staleOnServer) return;
    final stops = _errorsOf(e).stops;
    final at = stops.step(_errorAt, forward: forward);
    _errorAt = at;
    _goToError(e, stops.stops[at]);
  }

  /// The errors of the last action as the form shows them: the messages, those
  /// that no field or cell shows (the lines of the banner: the whole document,
  /// a field the form does not show, a row of a matrix that no cell shows; with
  /// [cellsToo], the messages of the cells too) and the places to go to.
  ({ValidationErrors errors, List<ValidationError> unshown, ErrorStops stops})
  _errorsOf(DocumentEditor e, {bool cellsToo = false}) {
    final meta = e.meta;
    final doc = e.doc!;
    final errors = e.validationErrors;
    final order = _orderOf(e);
    final matrix = [
      for (final t in meta.tables)
        if (t.shape.isMatrix)
          ...MatrixGrid.unshown(
            t,
            doc.rows(t.name),
            errors,
            values: doc.header,
          ),
    ];
    final unshown = {
      ...errors.unmapped(order),
      ...matrix,
      // A finger has no hover: the message of a cell is read nowhere else.
      if (cellsToo) ...errors.all.where((m) => m.table != null),
    };
    return (
      errors: errors,
      unshown: [
        for (final m in errors.all)
          if (unshown.contains(m)) m,
      ],
      stops: ErrorStops.of(errors, order, unshown: matrix),
    );
  }

  /// Puts the keyboard on [stop], once the form has been built with the
  /// errors; a place the form does not have leads to the banner.
  void _goToError(DocumentEditor e, ErrorStop stop) {
    switch (stop) {
      case FieldStop(:final field):
        final comment =
            e.meta.fieldByRole(FieldRole.comment)?.name ?? 'comment';
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted) return;
          if (field == comment) {
            _commentFocus.requestFocus();
            final place = _commentFocus.context;
            if (place != null) unawaited(revealSmoothly(place));
          } else if (!(_headerKey.currentState?.showError(field) ?? false)) {
            _showErrorNote();
          }
        });
        // F8 changes nothing else, so this requests the frame the callback
        // needs.
        WidgetsBinding.instance.ensureVisualUpdate();
      case CellStop(:final table, :final row, :final column):
        final index = e.tables.indexWhere((t) => t.name == table);
        if (index < 0) return _showErrorNote();
        _update(() => _tableIndex = index);
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted) return;
          // The table part is a grid of rows or a matrix, whichever is shown.
          // An error on the whole table goes to its first row, or to the empty
          // grid (Ins adds a row).
          _gridKey(table).currentState?.focusCell(row ?? 0, column);
          _matrixKey(table).currentState?.focusCell(row ?? 0, column);
        });
      case BannerStop():
        _showErrorNote();
    }
  }

  /// The error banner takes the keyboard (a screen reader reads it) and
  /// flashes, and a phone form scrolls smoothly to it. On a phone the banner is
  /// in the single scroll of the form and is out of sight after «Провести» at
  /// the bottom of a long form.
  void _showErrorNote() {
    _update(() => _errorNotePulse++);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _errorNoteFocus.requestFocus();
      final place = _errorNoteKey.currentContext;
      if (place != null) unawaited(revealSmoothly(place, alignment: 0));
    });
  }

  // --- «Провести», «Провести і закрити» ------------------------------------

  /// «Провести» (Ctrl+Shift+Enter; Ctrl+Enter with «Після проведення
  /// лишатися в документі»): posts and keeps the form open.
  Future<String?> _postAndStay() async {
    await _post();
    return null;
  }

  /// Posts and keeps the form open: shows «Документ проведено» (with the
  /// warnings) and smoothly opens the postings panel on what the posting made.
  /// The keyboard stays where it was, as after Ctrl+S. A new document gets its
  /// address first, and its page opens the panel ([_revealPostings]).
  /// «Провести» in the panel and the posting that «Ввести на підставі» asks for
  /// use this too.
  Future<void> _post() async {
    if (!_commitPendingEdits()) return;
    final saved = await _editor!.post();
    await _afterSave(saved, '', posted: true);
  }

  /// After «Провести», smoothly expands the postings panel on the tab of the
  /// movements, not on the related documents, the versions or the files, which
  /// posting did not make. On a phone the form scrolls smoothly to the panel.
  /// The keyboard does not move.
  void _revealPostings() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _update(() {
        // The posted layout (docFormSplitId) is the one shown now, and its
        // stored state must not collapse what was just asked to open.
        _splitId = docFormSplitIdOf(_editor?.doc, _editor?.meta);
        if (!_showsMovements(_panelTab)) _panelTab = PanelTabs.gl;
      });
      _setPanelCollapsed(false);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        if (_flowPostingsKey.currentContext case final panel?) {
          unawaited(revealSmoothly(panel, alignment: 0));
        }
      });
    });
  }

  /// Whether the panel tab [tab] shows the result of posting: the entries
  /// (`null`, the default) or the movements of a register.
  static bool _showsMovements(String? tab) =>
      tab == null ||
      !{PanelTabs.related, PanelTabs.versions, PanelTabs.files}.contains(tab);

  // ---------------------------------------------------------------------------

  Future<String?> _save() async {
    if (!_commitPendingEdits()) return null;
    final saved = await _editor!.save();
    await _afterSave(saved, 'Документ записано');
    return null;
  }

  /// «Провести і закрити» (Ctrl+Enter): posts and closes the form.
  Future<String?> _postAndClose() async {
    if (!_commitPendingEdits()) return null;
    final saved = await _editor!.post();
    if (saved == null) {
      await _afterSave(null, '');
      return null;
    }
    // The form closes, so the snack bar carries the warnings of the posted
    // document.
    if (mounted) showPostedSnack(context, saved);
    await _close();
    return null;
  }

  /// Ctrl+Enter of a type that is not posted: saves and closes the form.
  Future<String?> _saveAndClose() async {
    if (!_commitPendingEdits()) return null;
    final saved = await _editor!.save();
    if (saved == null) {
      await _afterSave(null, '');
      return null;
    }
    if (mounted) showInfoSnack(context, 'Документ записано');
    await _close();
    return null;
  }

  /// Runs a module form command («Заповнити за обліковими залишками»): replaces
  /// the edited document with the server's response; nothing is saved. A
  /// command with parameters («Джерело» of «Заповнити» of the staffing table)
  /// first asks for them in a dialog form, filled with the values the server
  /// proposes for this document over the defaults of the fields. Enter goes
  /// through the fields to the main button, Ctrl+Enter runs immediately, and
  /// the error of a parameter appears under its field.
  Future<String?> _runCommand(CommandMeta command) async {
    if (!_commitPendingEdits()) return null;
    final editor = _editor!;
    final done = '«${command.label}»: виконано, документ не записано';
    if (command.params.isEmpty) {
      final d = await editor.runCommand(command.method);
      return d == null ? null : done;
    }
    final doc = editor.doc!;
    final d = await showFormDialog<Document?>(
      context,
      id: 'command-params',
      title: command.label,
      fields: command.params,
      initial: {
        for (final f in command.params)
          if (f.defaultValue != null) f.name: f.defaultValue,
        ...?doc.availableActions.paramsOf(command.id),
      },
      saveLabel: command.label,
      org: doc.org,
      save: (values) => editor.runCommand(
        command.method,
        params: _commandParamsOf(command.params, values),
        rethrowErrors: true,
      ),
    );
    return d == null ? null : done;
  }

  Future<String?> _unpost() async {
    final d = await _editor!.unpost();
    return d == null ? null : 'Проведення скасовано';
  }

  Future<String?> _toggleDeletion() async {
    await _editor!.toggleDeletionMark();
    return null;
  }

  /// Actions that need a saved document save pending changes first.
  Future<bool> _ensureSaved() async {
    final e = _editor!;
    if (!_commitPendingEdits()) return false;
    if (!e.dirty && !(e.doc?.isNew ?? true)) return true;
    final saved = await e.save();
    return saved != null && !saved.isNew;
  }

  /// «Скопіювати»: the copy gets the working date of a new document,
  /// so that it does not vanish from the journal.
  Future<String?> _copy() async {
    if (!await _ensureSaved() || !mounted) return null;
    final e = _editor!;
    final date = (await _draftDate(e.doc!.org)).date;
    if (!mounted) return null;
    final copy = await e.copy(date: date);
    if (copy == null || !mounted) return null;
    if (!copy.isNew) {
      unawaited(context.push(AppRoutes.document(copy.id!), extra: copy));
    } else {
      unawaited(context.push(AppRoutes.newDocument(copy.type), extra: copy));
    }
    return null;
  }

  /// «⋮ → Змінити номер». The form shows «Внутрішній №» read-only; this
  /// explicit command gives the saved document the number of its paper original
  /// made earlier (a cash order of the journal КО-3). Unsaved changes are saved
  /// first, as «Скопіювати» does. The dialog is the confirmation: it states the
  /// number the document has, that the new one must be free in its kind, its
  /// organization and its year, and that the change log records it. A server
  /// rejection (the number is taken) stays under the field.
  Future<void> _changeNumber() async {
    if (!await _ensureSaved() || !mounted) return;
    final e = _editor!;
    final doc = e.doc;
    final id = doc?.id;
    if (doc == null || id == null) return;
    final old = doc.number ?? '';
    final saved = await showAppDialog<Document>(
      context,
      builder: (_) => FormDialog<Document>(
        id: 'doc-number',
        title: 'Змінити внутрішній №',
        message: changeNumberMessage(doc),
        fields: const [
          FieldMeta(
            name: 'number',
            label: 'Новий внутрішній №',
            kind: FieldKind.string,
            required: true,
          ),
        ],
        initial: {'number': old},
        saveLabel: 'Змінити',
        save: (values) => e.api.docNumberSet(
          id,
          '${values['number'] ?? ''}'.trim(),
          expectedVersion: doc.version,
        ),
      ),
    );
    if (saved == null || !mounted) return;
    e.open(saved);
    showInfoSnack(
      context,
      '${DocNumber.label} змінено: $old → ${saved.number ?? ''}',
    );
  }

  /// The print forms of the menu: for a saved document, those that apply to it
  /// (`print.form.list {docId}`), otherwise the forms of its type. [ref]
  /// belongs to the button or the menu that shows them (a `Consumer`), so the
  /// server's response rebuilds only that part, not the whole form.
  List<PrintFormMeta> _printForms(
    WidgetRef ref,
    Document doc,
    DocumentTypeMeta meta,
  ) {
    final id = doc.id;
    if (doc.isNew || id == null) return meta.printForms;
    final forms = ref
        .watch(documentPrintFormsProvider((id, doc.version)))
        .value;
    return forms == null || forms.isEmpty ? meta.printForms : forms;
  }

  /// Prints [form] (`null`: the default form of the type). The server
  /// prints the saved document, so a new or changed one is offered to be
  /// saved first.
  Future<String?> _print([PrintFormMeta? form]) async {
    final e = _editor;
    if (e == null || e.busy || printing) return null;
    if (!_commitPendingEdits()) return null;
    final doc = e.doc!;
    final editable = doc.availableActions.isEnabled(_Ids.edit);
    if (doc.isNew || (e.dirty && editable)) {
      final choice = await askSaveBeforePrint(
        context,
        isNew: doc.isNew,
        posted: doc.isPosted,
      );
      if (choice == null || !mounted) return null;
      if (choice == PrintSaveChoice.save) {
        final saved = await e.save();
        if (saved == null || saved.isNew || !mounted) return null;
        // Start printing before a new document's page is replaced by the
        // page of the saved one (this state is disposed then).
        unawaited(
          printTarget(
            DocumentPrint(
              saved.id!,
              form: form?.code,
              language: form?.language,
            ),
          ),
        );
        await _afterSave(saved, 'Документ записано');
        return null;
      }
    }
    await printTarget(
      DocumentPrint(doc.id!, form: form?.code, language: form?.language),
    );
    return null;
  }

  /// The title bar: the status, the buttons of the actions, «На підставі
  /// ▾», «Друк», «⋮».
  List<Widget> _toolbar(
    DocumentFormContext form,
    List<AppAction> actions,
    DocumentExtensions extension, {
    List<PlaceButton> post = const [],
  }) {
    final doc = form.doc;
    final print = actions.where((a) => a.id == _Ids.print).firstOrNull;
    final reason = print?.disabledReason;
    final buttons = _buttonIds(form, actions);
    // A new document has not been saved yet, so it does not say «Записано».
    final postable = form.meta.postable || doc.isNew;
    // A phone: «Записати», the main «Провести» and «⋮» with the rest.
    if (DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width)) {
      final phone = {
        for (final a in actions)
          if (_onPhone(a)) a.id,
      };
      return [
        DocStatusBadge(
          status: doc.status,
          deletionMark: doc.deletionMark,
          postable: postable,
          prominent: true,
        ),
        const SizedBox(width: DsSpace.md),
        ActionButtons(
          only: [
            for (final id in buttons)
              if (phone.contains(id)) id,
          ],
        ),
        // The buttons it leaves out are entries of «⋮» (actions without a
        // button), along with «Друк».
        _moreMenu(form, actions, extension, withPrint: print != null),
      ];
    }
    return [
      DocStatusBadge(
        status: doc.status,
        deletionMark: doc.deletionMark,
        postable: postable,
        prominent: true,
      ),
      const SizedBox(width: DsSpace.md),
      ..._buttonsWithPostPlace(buttons, post),
      // No button «Дт/Кт» (the tabs of the panel under the form are always
      // there, and its divider sets its size): Ctrl+Shift+D and
      // «⋮ → Результат проведення» open it.
      const SizedBox(width: DsSpace.md),
      // «На підставі ▾» lists the kinds of documents entered on this one. As in
      // BAS, the button is on the panel of the form, not only in «⋮»; Alt+B
      // opens the same menu.
      if (actions.any((a) => a.id == _Ids.basedOn))
        _basedOnButtonOf(form, actions),
      if (print != null)
        ActionTarget(
          ids: {_Ids.print, _Ids.printSave},
          // The forms of this document come after the form: they build the
          // button only.
          child: Consumer(
            builder: (context, ref, _) => PrintButton(
              key: const Key('doc-print'),
              idPrefix: 'doc-print',
              forms: _printForms(ref, doc, form.meta),
              enabled: print.enabled && !form.editor.busy,
              disabledReason: print.enabled ? null : reason,
              busy: printing,
              onPrint: (f) => unawaited(_print(f)),
            ),
          ),
        ),
      _moreMenu(form, actions, extension),
    ];
  }
}

/// The title bar buttons [buttons] with the icons of the actions that the
/// modules put beside «Провести» ([post]), placed right after «Провести ▾».
/// They are icons, not labels: at 1280 the bar
/// of a posted document holds «На підставі ▾», «Друк ▾» and the commands of the
/// type, and a label would push it to a second line. When «Провести» is not on
/// the bar (a closed period, a service document), these actions have no button:
/// «⋮» lists them, as on a phone.
List<Widget> _buttonsWithPostPlace(
  List<String> buttons,
  List<PlaceButton> post,
) {
  final at = buttons.lastIndexWhere(
    (id) => id == _Ids.post || id == _Ids.postStay,
  );
  if (post.isEmpty || at < 0) return [ActionButtons(only: buttons)];
  final rest = buttons.sublist(at + 1);
  return [
    ActionButtons(only: buttons.sublist(0, at + 1)),
    const SizedBox(width: DsSpace.xs),
    PlaceActions(
      key: const Key('place-post'),
      actions: post,
      look: PlaceLook.icon,
    ),
    if (rest.isNotEmpty) ...[
      const SizedBox(width: DsSpace.xs),
      ActionButtons(only: rest),
    ],
  ];
}

/// Converts the values of a command's parameter dialog into what the method
/// takes: the parameters themselves (not the representations of the chosen
/// references), only those the form shows (a hidden one, such as «Підрозділ»
/// while «Охоплення» is «Усі працівники», is not sent), and no blanks.
Map<String, Object?> _commandParamsOf(
  List<FieldMeta> params,
  Map<String, Object?> values,
) => {
  for (final f in params)
    if (FieldStates.unknown.viewOf(f, values).visible &&
        values[f.name] != null &&
        '${values[f.name]}'.trim().isNotEmpty)
      f.name: values[f.name],
};
