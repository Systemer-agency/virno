/// The single way a page tells a bug report and the screen context of the
/// modules (`shell/screen_context.dart`) what it shows (a document, a catalog
/// item, a report). The page is registered for its lifetime and announces every
/// change of its state, so a module hears «the form was posted» without asking
/// every second.
library;

import 'package:flutter/widgets.dart';

import 'client_diagnostics.dart';

/// A page that shows an object: [pageContext] is read when a report is
/// collected or a module reads the screen; each `setState` and each
/// [pageContextChanged] tells [ClientDiagnostics.changes] that it may have
/// changed.
mixin PageContextState<T extends StatefulWidget> on State<T> {
  /// What the page shows now; `null` while there is nothing yet (it is
  /// loading).
  PageContext? get pageContext;

  /// The page's route. Once it is popped, the page counts as showing nothing,
  /// although it stays on screen during the closing animation: the current
  /// screen is already the page below.
  ModalRoute<Object?>? _pageRoute;

  @override
  void initState() {
    super.initState();
    ClientDiagnostics.instance.setPage(this, () {
      if (_pageRoute case final route? when !route.isActive) return null;
      return pageContext;
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _pageRoute = ModalRoute.of(context);
  }

  @override
  void dispose() {
    ClientDiagnostics.instance.removePage(this);
    super.dispose();
  }

  @override
  void setState(VoidCallback fn) {
    super.setState(fn);
    pageContextChanged();
  }

  /// Call this when what the page shows may have changed without the page's
  /// `setState` (a form editor, its own listener).
  void pageContextChanged() => ClientDiagnostics.instance.pageChanged(this);
}
