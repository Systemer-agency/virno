import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../../core/models/models.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/unload_guard.dart';
import '../../../shell/routes.dart';
import 'catalog_item_form.dart';

/// How a catalog item card closes: «←», Esc, Ctrl+Enter and, through
/// [LeaveGuards], the side menu, Ctrl+K, Alt+digit, links and browser history.
/// With unsaved changes the card asks «Записати й закрити» / «Закрити без
/// запису» / «Продовжити редагування» ([showUnsavedChangesDialog]), as BAS does
/// (Так / Ні / Скасувати).
mixin CatalogItemLeave on ConsumerState<CatalogItemForm> {
  /// The card's item; `null` while it loads.
  CatalogItem? get item;

  /// The last item saved in the card (a card opened from a field returns
  /// it).
  CatalogItem? get lastSaved;

  /// Saves before leaving; `false` keeps the card open (it shows why).
  Future<bool> saveBeforeLeave();

  /// The card has unsaved changes ([markDirty]).
  bool get dirty => _dirty;
  bool _dirty = false;

  /// Set once the user agreed to close the card (or there was nothing to keep):
  /// the route's `onExit` that follows the pop must not ask again.
  bool get leaving => _leaving;
  bool _leaving = false;

  /// The card's own close was agreed, but its pop or `go` has not reached the
  /// route's `onExit` yet.
  bool _closing = false;

  /// The «Закрити картку?» question, open only once at a time: a navigation
  /// that arrives while it is open (the browser «Назад», an address) takes its
  /// answer ([LeaveQuestion]).
  final _leaveQuestion = LeaveQuestion();

  /// Makes the browser ask before a reload or closing the tab while the card
  /// has unsaved changes.
  final _unloadGuard = UnloadGuard();

  /// Sets [dirty] (inside a `setState`) and arms the browser's question.
  void markDirty(bool dirty) {
    _dirty = dirty;
    _unloadGuard.active = dirty && !_leaving;
  }

  @override
  void initState() {
    super.initState();
    if (widget.leaveKey case final key?) {
      LeaveGuards.register(key, _onRouteExit);
    }
    if (widget.embedded) LeaveGuards.registerDialog(_onPageLeave);
  }

  @override
  void dispose() {
    if (widget.leaveKey case final key?) {
      LeaveGuards.unregister(key, _onRouteExit);
    }
    LeaveGuards.unregisterDialog(_onPageLeave);
    _unloadGuard.dispose();
    super.dispose();
  }

  /// The page under a card opened from a field is about to change, so the card
  /// asks about its unsaved changes before `ClosesWithPage` removes it.
  FutureOr<bool> _onPageLeave() {
    _dropStaleLeave();
    final answer = _confirmLeave();
    if (answer is bool) return _left(answer);
    return answer.then(_left);
  }

  /// Whether the card may close; synchronous if there is nothing to ask.
  FutureOr<bool> _confirmLeave() {
    if (_leaving || !_dirty || item == null || !mounted) return true;
    return _leaveQuestion.ask(_askLeave);
  }

  /// `GoRoute.onExit` of the card's route ([LeaveGuards]).
  FutureOr<bool> _onRouteExit() {
    if (_closing) {
      // The card's own close is already agreed.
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

  /// Forgets an agreement to leave that no navigation used.
  ///
  /// go_router asks the `onExit` of every page a navigation leaves, the deepest
  /// first: a card opened from another card (a contract from the counterparty)
  /// agrees, then the counterparty card below asks about its own changes and
  /// «Продовжити редагування» cancels the navigation. The card stays on screen;
  /// without this, its Ctrl+Enter, «Записати і закрити», «←» and Esc would do
  /// nothing, and the next navigation would not ask about new changes.
  void _dropStaleLeave() {
    if (!_leaving) return;
    _leaving = false;
    _unloadGuard.active = _dirty;
  }

  Future<bool> _askLeave() async {
    final item = this.item!;
    final meta = widget.meta;
    final name = item.isNew || item.display.trim().isEmpty
        ? '${item.kindLabel(meta.label)}: ${item.isGroup ? 'нова група' : 'новий елемент'}'
        : '${item.kindLabel(meta.label)}: ${item.display}';
    final choice = await showUnsavedChangesDialog(
      context,
      title: 'Закрити картку?',
      message:
          'Зміни в картці «$name» не записано. '
          'Якщо закрити без запису, їх буде втрачено.',
      keyPrefix: 'catalog-leave',
    );
    if (!mounted) return false;
    return switch (choice) {
      UnsavedChoice.discard => true,
      // The card shows why a save failed; it then stays open.
      UnsavedChoice.save => saveBeforeLeave(),
      null => false,
    };
  }

  /// Closes the card after asking about unsaved changes: a card opened from a
  /// field returns [lastSaved], and a page goes back.
  Future<void> close() async {
    if (_closing || _leaveQuestion.isOpen) return;
    _dropStaleLeave();
    final agreed = await _confirmLeave();
    // If a navigation arrived while the question was open, it took the answer
    // and leaves the card itself.
    if (_leaveQuestion.takeJoined() || !agreed || !mounted) return;
    _closing = true;
    _left(true);
    if (widget.onClose case final onClose?) {
      onClose(lastSaved);
      return;
    }
    if (context.canPop()) {
      context.pop();
    } else {
      context.go(AppRoutes.catalog(widget.meta.code));
    }
  }
}
