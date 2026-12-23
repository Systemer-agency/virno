/// The contract of a page that writes what the user typed. A page, or a part of
/// one, outside the form builders (the accounting policy, the settings of a
/// declaration, the comparatives of the statements) keeps its typed data the
/// way a document form does. Its `ActionHost` has «Записати (Ctrl+S)»
/// (`AppCommands.save`), and an [UnsavedGuard] around it asks before the data
/// is lost:
///
/// * leaving the page (the side menu, Ctrl+K, Alt+digit, «←», Esc, the browser
///   «Назад») asks «Записати і закрити / Закрити без запису / Продовжити
///   редагування» (`showUnsavedChangesDialog`) through the `onExit` of the
///   route ([LeaveGuards.registerPart]); in a dialog, Esc, «Закрити» and the
///   browser «Назад» ask the same before the dialog closes (`PopScope`), and so
///   does leaving the page under it ([LeaveGuards.registerDialog]);
/// * switching a tab of the page (`AppTabView` builds the shown tab only) asks
///   the same before the tab goes ([AppTabView.guardLeave]);
/// * a reload or a closed tab of the browser shows the browser's own question
///   ([UnloadGuard]).
///
/// The architecture test `mutating_pages_test.dart` holds every page of
/// `lib/features/` that writes typed data to this contract.
library;

import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:go_router/go_router.dart';

import '../ds/dialogs/unsaved_changes_dialog/unsaved_changes_dialog.dart';
import '../ds/tabs/app_tab_bar/app_tab_bar.dart';
import '../unload_guard.dart';

class UnsavedGuard extends StatefulWidget {
  const UnsavedGuard({
    super.key,
    required this.dirty,
    this.changes,
    required this.save,
    required this.discard,
    required this.title,
    required this.message,
    this.keyPrefix = 'page-unsaved',
    required this.child,
  });

  /// The keys of the question (`<prefix>-dialog`, `-stay`, `-discard`,
  /// `-save`), by which the tests and the driver find it.
  final String keyPrefix;

  /// Whether something is typed but not written, read when it matters (a
  /// navigation asks, [changes] ticks, the guard is rebuilt).
  final bool Function() dirty;

  /// Ticks when [dirty] may have changed without a rebuild of the guard (a
  /// `FormModel` of the part): the browser's question follows it.
  final Listenable? changes;

  /// Writes it, returning `true` once written (the question then lets the page
  /// go). A `null` callback means it cannot be written now, so the question has
  /// no «Записати і закрити».
  final Future<bool> Function()? save;

  /// Drops what is typed («Закрити без запису»).
  final VoidCallback discard;

  /// The question: «Закрити облікову політику?».
  final String title;

  /// What is lost: «Облікову політику змінено і не записано…».
  final String message;

  final Widget child;

  @override
  State<UnsavedGuard> createState() => _UnsavedGuardState();
}

class _UnsavedGuardState extends State<UnsavedGuard> {
  final _unload = UnloadGuard();
  final _question = LeaveQuestion();
  LocalKey? _page;

  /// The part is in a dialog (its route is no page of the router).
  bool _inDialog = false;

  /// Removes [_check] from the tabs the part is in ([AppTabView.guardLeave]).
  VoidCallback? _untab;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // The page of the route the part is on: `GoRouter` gives each page its
    // `pageKey`, the key its route's `onExit` asks by.
    final route = ModalRoute.of(context);
    final settings = route?.settings;
    final page = settings is Page ? settings.key : null;
    final inDialog = route is PopupRoute;
    // The route of a page: a navigation to it with other parameters asks.
    if (!inDialog) LeaveGuards.registerRoute(_check, route);
    if (inDialog != _inDialog) {
      _inDialog = inDialog;
      if (inDialog) {
        LeaveGuards.registerDialog(_check);
      } else {
        LeaveGuards.unregisterDialog(_check);
      }
    }
    // A tab of the page goes away with what is typed in it, so switching it
    // asks.
    _untab?.call();
    _untab = inDialog ? null : AppTabView.guardLeave(context, _check);
    if (page == _page) return;
    if (_page case final old?) LeaveGuards.unregisterPart(old, _check);
    _page = page;
    if (page != null) LeaveGuards.registerPart(page, _check);
    assert(() {
      // The route of the page asks its parts: `onExit: LeaveGuards.onExit`.
      // This reads the top page of the router without depending on its state; a
      // page outside the router (a test of the part alone) has none.
      final top = GoRouter.maybeOf(context)
          ?.routerDelegate
          .currentConfiguration
          .matches
          .lastOrNull;
      final route = top?.route;
      if (page != null &&
          top?.pageKey == page &&
          route is GoRoute &&
          route.onExit == null) {
        throw FlutterError(
          'UnsavedGuard on the route «${route.path}» without '
          '`onExit: LeaveGuards.onExit`: leaving it would drop what is typed '
          'without a question.',
        );
      }
      return true;
    }());
  }

  void _follow() {
    final dirty = widget.dirty();
    _unload.active = dirty;
    // A dialog's `PopScope` follows it.
    if (_inDialog && dirty != _dirtyShown && mounted) {
      setState(() => _dirtyShown = dirty);
    }
  }

  bool _dirtyShown = false;

  @override
  void didUpdateWidget(UnsavedGuard old) {
    super.didUpdateWidget(old);
    if (old.changes != widget.changes) {
      old.changes?.removeListener(_follow);
      widget.changes?.addListener(_follow);
    }
    _follow();
  }

  @override
  void initState() {
    super.initState();
    widget.changes?.addListener(_follow);
    _follow();
  }

  @override
  void dispose() {
    widget.changes?.removeListener(_follow);
    _untab?.call();
    if (_inDialog) LeaveGuards.unregisterDialog(_check);
    LeaveGuards.registerRoute(_check, null);
    if (_page case final page?) LeaveGuards.unregisterPart(page, _check);
    _unload.dispose();
    super.dispose();
  }

  FutureOr<bool> _check() {
    if (!mounted || !widget.dirty()) return true;
    return _question.ask(_ask);
  }

  Future<bool> _ask() async {
    final save = widget.save;
    final choice = await showUnsavedChangesDialog(
      context,
      title: widget.title,
      message: widget.message,
      canSave: save != null,
      keyPrefix: widget.keyPrefix,
    );
    if (!mounted) return true;
    switch (choice) {
      case UnsavedChoice.discard:
        widget.discard();
        return true;
      case UnsavedChoice.save:
        return save != null && await save() && mounted && !widget.dirty();
      case null:
        return false;
    }
  }

  /// Set once the dialog may close: its data was written or dropped.
  bool _released = false;

  @override
  Widget build(BuildContext context) {
    if (!_inDialog) return widget.child;
    final dirty = widget.dirty();
    _dirtyShown = dirty;
    return PopScope<Object?>(
      canPop: _released || !dirty,
      onPopInvokedWithResult: (didPop, result) async {
        if (didPop) return;
        final navigator = Navigator.of(context);
        final route = ModalRoute.of(context);
        // Read again: a dialog that has just written its data closes itself
        // with its result, before a rebuild could let it.
        if (widget.dirty() && !await _check()) return;
        // The dialog may have closed itself meanwhile (its «Записати і закрити»
        // wrote and popped): only the dialog still on top is popped.
        if (!mounted || _released) return;
        setState(() => _released = true);
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (route != null && route.isCurrent) navigator.pop(result);
        });
      },
      child: widget.child,
    );
  }
}
