part of 'document_form_page.dart';

/// The strips over the header, top to bottom.
extension _DocumentNotes on _DocumentFormPageState {
  /// The error of the last action ([FormErrorNote]). The field messages are
  /// under the fields and in the cells; the strip says that the document has
  /// errors and how many, leads to the next one and lists only those the form
  /// has no place for (the whole document, a field it does not show, a row of a
  /// matrix that no cell shows).
  Widget _errorNote(
    DocumentEditor e,
    Object error, {
    List<PlaceButton> refusal = const [],
  }) {
    // A finger reads the message of a cell nowhere else: no hover, no tooltip.
    final shown = _errorsOf(
      e,
      cellsToo: InputModeScope.of(context) == InputMode.touch,
    );
    return FormErrorNote(
      error: error,
      errors: shown.errors,
      unshown: shown.unshown,
      stops: shown.stops,
      onNext: () => _stepError(forward: true),
      onClose: e.clearError,
      focusNode: _errorNoteFocus,
      pulse: _errorNotePulse,
      // What the modules put beside the rejection.
      actions: refusal.isEmpty ? null : PlaceActions(actions: refusal),
    );
  }

  List<Widget> _notes(
    DocumentFormContext form,
    DocumentExtensions extension, {
    List<PlaceButton> refusal = const [],
  }) {
    final e = form.editor;
    final doc = form.doc;
    final meta = form.meta;
    // Why the whole document is read-only, stated once for the form
    // (`fieldStates[""]`): no right to change it, or a closed period, each with
    // its own strip (`cause`).
    final whole = doc.fieldStates.stateOf('');
    final reason = whole.hint;
    return [
      // The working period and the lock date build the strip only, not
      // the form.
      if (doc.isNew && !_periodNoteDismissed)
        Consumer(
          key: const ValueKey('period-note-strip'),
          builder: (context, ref, _) => PeriodNote(
            date: doc.date,
            period: ref.watch(workingPeriodProvider),
            lockDate: ref.watch(lockDateProvider(doc.org)).value,
            onSwitch: () => _update(() => _periodNoteDismissed = true),
            onDismiss: () => _update(() => _periodNoteDismissed = true),
          ),
        ),
      // The roles changed, and the user no longer has access to the document.
      if (e.accessLost case final lost?)
        _AccessLostNote(message: lost.message, dirty: e.dirty || doc.isNew),
      if (meta.system) const _SystemDocumentNote(),
      if (reason != null && !meta.system)
        whole.cause == ReadOnlyCause.access
            ? _NoRightNote(text: reason)
            : _LockedNote(text: reason),
      // The state outside the books (ЄРПН of a tax invoice: `vat`).
      ...extension.statusBanners(form),
      // The state in the books beside the status (`businessState`).
      if (doc.businessState case final state? when !doc.isNew)
        _BusinessStateStrip(state: state),
      // Who else has the document open.
      ObjectPresence(
        object: doc.id == null ? null : documentPresence(doc.id!),
        editing: e.dirty,
      ),
      // The saved version had explanations; the changed form has none.
      if (_opener case final opener? when e.dirty && e.explainedOnSave)
        _ExplainAfterSaveNote(text: opener.afterSave),
      ...extension.banners(form),
      // The values a module put into the form: how many, and the only way to
      // undo them while they are the last edit.
      if (e.canUndoAssisted)
        _AssistedNote(
          text: assistedText(e.assistedBy, e.assistedCount),
          onUndo: e.undoAssisted,
        ),
      // The parts of the initial body that the type does not have are shown,
      // not silently dropped.
      if (_notAccepted.isNotEmpty)
        NoticeBanner(
          key: const Key('prepared-not-accepted'),
          tone: StatusTone.warning,
          strip: true,
          text: 'Не все з підготовленого вмісту прийнято',
          details: _notAccepted,
          onClose: () => _update(() => _notAccepted = const []),
        ),
      if (e.staleOnServer)
        _StaleNote(
          error: e.actionError,
          dirty: e.dirty,
          author: staleAuthorText(e),
          onReload: e.busy ? null : () => unawaited(e.reload()),
          onCompare: e.busy || e.staleBy == null
              ? null
              : () => unawaited(compareStaleDocument(context, ref, e)),
        )
      else if (e.actionError case final error?)
        KeyedSubtree(
          key: _errorNoteKey,
          child: _errorNote(e, error, refusal: refusal),
        )
      // Current warnings: of the saved document, and while editing those of
      // the last `doc.recalculate` answer (VAT 0,00 from a
      // nonresident must be explained as it is filled in).
      else if (doc.warnings.isNotEmpty)
        _WarningsNote(warnings: doc.warnings),
      // A damaged stored value: the fields are marked and the banner says what
      // to do; posting and printing wait until it is fixed.
      if (doc.damaged.isNotEmpty)
        NoticeBanner(
          key: const Key('document-damaged'),
          tone: StatusTone.error,
          strip: true,
          text: damagedText,
          details: [for (final d in doc.damaged) d.message],
        ),
    ];
  }
}

/// «Помічник заповнив 2 поля · Повернути, як було (Ctrl+Z)»: a module put
/// values into the form, and the button or Ctrl+Z outside a text field restores
/// the form exactly as it was before them. The marked fields stay marked until
/// the save.
class _AssistedNote extends StatelessWidget {
  const _AssistedNote({required this.text, required this.onUndo});

  final String text;
  final VoidCallback onUndo;

  static const undoKey = PrimaryActivator(LogicalKeyboardKey.keyZ);

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('assisted-note'),
    tone: StatusTone.info,
    icon: Icons.edit_note,
    strip: true,
    dense: true,
    text: text,
    actions: [
      TextButton.icon(
        key: const Key('assisted-undo'),
        onPressed: onUndo,
        icon: const Icon(Icons.undo),
        label: Text(
          AppCommands.withKey(context, 'Повернути, як було', undoKey),
        ),
      ),
    ],
  );
}

/// «Пояснення розрахунків — після запису (Ctrl+S)»: the form was changed
/// after the save that had the explanations (their «?» are gone).
class _ExplainAfterSaveNote extends StatelessWidget {
  const _ExplainAfterSaveNote({required this.text});

  /// The text from the module that opens the explanations.
  final String text;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('explain-after-save'),
    tone: StatusTone.neutral,
    dense: true,
    strip: true,
    text: withHostKey(context, text, AppCommands.save),
  );
}

/// Document warnings (`warnings` of `doc.get` / `doc.save` and, while the form
/// is edited, of the last `doc.recalculate`). They do not block saving or
/// posting, but the accountant should see them, e.g. a draft with another
/// counterparty's contract, or VAT not singled out for a nonresident. They are
/// shown like every server notice ([ServerNotices]): the message, why and what
/// to do.
///
/// The strip never takes over the form (otherwise eight warnings of four lines
/// each fill a 1280×700 window and put the fields, the table and the totals out
/// of reach). A repeated notice is said once with the number of times it came
/// («… (×3)»). Of several notices the first is shown with «Ще N»; pressing it
/// shows all of them in a separately scrolling box no taller than
/// [_warningsShare] of the window.
class _WarningsNote extends StatefulWidget {
  const _WarningsNote({required this.warnings});

  final List<ServerNotice> warnings;

  @override
  State<_WarningsNote> createState() => _WarningsNoteState();
}

/// The largest share of the window height that the open warning list takes; it
/// scrolls inside.
const double _warningsShare = 0.25;

/// Returns [warnings] with repeats merged into one notice with the message
/// «текст (×N)», in the order in which they first appear. A repeat has the same
/// message, why and what to do.
List<ServerNotice> groupedWarnings(Iterable<ServerNotice> warnings) {
  final counts = <String, (ServerNotice, int)>{};
  for (final w in warnings) {
    counts.update(w.line, (e) => (e.$1, e.$2 + 1), ifAbsent: () => (w, 1));
  }
  return [
    for (final (w, n) in counts.values)
      n == 1
          ? w
          : ServerNotice(
              message: '${w.message} (×$n)',
              field: w.field,
              code: w.code,
              cause: w.cause,
              how: w.how,
            ),
  ];
}

class _WarningsNoteState extends State<_WarningsNote> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final grouped = groupedWarnings(widget.warnings);
    final more = grouped.length - 1;
    final notices = ServerNotices(
      _open || more == 0 ? grouped : grouped.take(1).toList(),
      key: const Key('doc-warnings'),
      strip: true,
      actions: [
        if (more > 0)
          TextButton(
            key: const Key('doc-warnings-more'),
            onPressed: () => setState(() => _open = !_open),
            child: Text(_open ? 'Згорнути' : 'Ще $more'),
          ),
      ],
    );
    if (!_open) return notices;
    return ConstrainedBox(
      constraints: BoxConstraints(
        maxHeight: MediaQuery.sizeOf(context).height * _warningsShare,
      ),
      child: SingleChildScrollView(child: notices),
    );
  }
}

/// Explains why the whole document is read-only (the server's reason: a
/// closed period).
class _LockedNote extends StatelessWidget {
  const _LockedNote({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('locked-period-note'),
    tone: StatusTone.info,
    icon: Icons.lock_clock_outlined,
    strip: true,
    text: text,
  );
}

/// Explains why the whole document is read-only for this user: the user lacks
/// the right to change it (the server's reason names the right, the user's
/// roles and the roles that give it). Unlike the closed-period strip, it has a
/// different key and icon.
class _NoRightNote extends StatelessWidget {
  const _NoRightNote({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('no-right-note'),
    tone: StatusTone.info,
    icon: Icons.lock_person_outlined,
    strip: true,
    text: text,
  );
}

/// The document was changed elsewhere (another window, a month closing)
/// while the form has unsaved changes, or saving hit a version conflict.
class _StaleNote extends StatelessWidget {
  const _StaleNote({
    required this.error,
    required this.dirty,
    required this.onReload,
    this.author,
    this.onCompare,
  });

  final Object? error;
  final bool dirty;
  final VoidCallback? onReload;

  /// «Цей документ змінено: Анна Коваль, 10:42.».
  final String? author;

  /// «Порівняти»: the server's version against the form.
  final VoidCallback? onCompare;

  @override
  Widget build(BuildContext context) {
    final e = error;
    final message = e is RpcException && e.isConflict
        ? e.message
        : author ??
              'Документ змінено на сервері (в іншому вікні або під час '
                  'закриття періоду).';
    return NoticeBanner(
      key: const Key('doc-stale-note'),
      tone: StatusTone.error,
      icon: Icons.sync_problem,
      strip: true,
      // The server's 1005 message already says what to do.
      text: dirty && !(e is RpcException && e.isConflict)
          ? '$message Оновлення покаже актуальну версію, '
                'незаписані зміни форми буде втрачено.'
          : message,
      actions: [
        if (onCompare != null)
          OutlinedButton(
            key: const Key('doc-stale-compare'),
            onPressed: onCompare,
            child: const Text('Порівняти'),
          ),
        FilledButton.tonalIcon(
          key: const Key('doc-reload'),
          onPressed: onReload,
          icon: const Icon(Icons.refresh),
          label: const Text('Оновити'),
        ),
      ],
    );
  }
}

/// Explains why a service document (`DocumentTypeMeta.system`) is read-only.
class _SystemDocumentNote extends StatelessWidget {
  const _SystemDocumentNote();

  @override
  Widget build(BuildContext context) => const NoticeBanner(
    key: Key('system-document-note'),
    tone: StatusTone.info,
    icon: Icons.lock_outline,
    strip: true,
    text:
        'Службовий документ: його формує програма (наприклад, під час '
        'закриття місяця). Змінити, провести чи скопіювати його вручну '
        'не можна.',
  );
}

/// The document's state in the books (`businessState`), such as «Не
/// підтверджена обліковими даними» of an incoming tax invoice whose credit the
/// first event does not cover yet, with what would change it.
class _BusinessStateStrip extends StatelessWidget {
  const _BusinessStateStrip({required this.state});

  final BusinessState state;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('business-state-strip'),
    tone: toneOfOutcome(state.outcome),
    icon: state.outcome == ValueOutcome.done
        ? Icons.verified_outlined
        : Icons.info_outline,
    strip: true,
    text: [state.label, ?state.hint].join('. '),
  );
}

/// «Немає доступу» above the form after the user's roles changed («Зміна прав
/// під час роботи»): the server's text and, if something was typed, that a save
/// will be rejected. The form keeps the input on screen, so nothing is lost
/// silently.
class _AccessLostNote extends StatelessWidget {
  const _AccessLostNote({required this.message, required this.dirty});

  final String message;
  final bool dirty;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('access-lost'),
    tone: StatusTone.error,
    strip: true,
    icon: Icons.lock_outline,
    text: dirty
        ? 'Немає доступу. $message\nЗапис буде відхилено: набране лишається '
              'у формі, але не збережене.'
        : 'Немає доступу. $message',
  );
}

/// The banner of a damaged document: a value in the database cannot be read as
/// its field requires.
const damagedText =
    'Збережене значення пошкоджено — виправте позначені поля й запишіть документ. '
    'Провести чи надрукувати його можна після виправлення';
