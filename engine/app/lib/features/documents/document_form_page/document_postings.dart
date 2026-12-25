part of 'document_form_page.dart';

/// The panel of postings under the form: collapsed or open, its tab, the focus
/// between it and the document.
extension _DocumentPostings on _DocumentFormPageState {
  /// Collapses or expands the postings panel. The divider keeps (and
  /// stores) the state itself; [_panelCollapsed] mirrors it for the header
  /// and the shortcuts.
  void _setPanelCollapsed(bool value) {
    final split = _splitKey.currentState;
    if (split != null && split.shownCollapsed != value) {
      split.setCollapsed(value); // calls _onPanelCollapsed
    } else if (value != _panelCollapsed) {
      _update(() => _panelCollapsed = value);
    }
  }

  void _onPanelCollapsed(bool value) {
    if (mounted && value != _panelCollapsed) {
      _update(() => _panelCollapsed = value);
    }
  }

  /// Selects a tab of the postings panel (expanding it) and remembers it
  /// for documents of this type.
  void _selectPanelTab(String tab) {
    _update(() => _panelTab = tab);
    _setPanelCollapsed(false);
    final type = _editor?.meta.code;
    if (type != null) {
      ref
          .read(layoutPrefsProvider.notifier)
          .set(UiPrefKeys.docFormPanelTab(type), tab);
    }
  }

  void _openPanelTab(String tab) {
    _selectPanelTab(tab);
    WidgetsBinding.instance.addPostFrameCallback((_) => _focusPanel());
  }

  /// [_openPanelTab] from «⋮». In the single scroll of a phone the panel lies
  /// past the edge of the screen, so it opens once the menu is off the screen:
  /// a box out of sight that changes under a menu still fading breaks the tree
  /// that Flutter gives a screen reader.
  Future<void> _openPanelFromMenu(String tab) async {
    if (FormBody.flowsIn(context)) await MenuRouteLayers.gone;
    if (mounted) _openPanelTab(tab);
  }

  void _focusPanel() {
    if (!mounted) return;
    // On a phone the panel is at the end of the form's single scroll.
    if (_flowPostingsKey.currentContext case final panel?) {
      unawaited(
        Scrollable.ensureVisible(
          panel,
          alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
        ),
      );
    }
    if (_panelFocus.context != null) {
      _panelFocus.requestFocus();
    } else {
      _panelScope.requestFocus();
    }
  }

  /// Back from the panel (Esc) or after collapsing it: the current table of
  /// the document, else the form.
  void _focusDocument() {
    final tables = _editor?.tables ?? const <TableMeta>[];
    if (tables.isNotEmpty) {
      final i = _tableIndex.clamp(0, tables.length - 1);
      final grid = _gridKey(tables[i].name).currentState;
      if (grid != null) {
        grid.focusGrid();
        return;
      }
    }
    FocusScope.of(context).requestFocus();
  }

  /// Whether the panel is collapsed now, by the split pane's own state (it may
  /// have been restored from the database after this form was built).
  bool get _panelIsCollapsed =>
      _splitKey.currentState?.shownCollapsed ?? _panelCollapsed;

  /// Ctrl+Shift+D (Alt+Shift+D): opens a collapsed panel with the focus in it,
  /// or gives the focus to an open one; pressed again in the panel, it
  /// collapses the panel and returns the focus to the document. There is no
  /// button: the panel's tabs are always under the form.
  void _togglePostings() {
    if (_panelIsCollapsed) {
      _setPanelCollapsed(false);
      WidgetsBinding.instance.addPostFrameCallback((_) => _focusPanel());
    } else if (_panelScope.hasFocus) {
      _setPanelCollapsed(true);
      _focusDocument();
    } else {
      _focusPanel();
    }
  }
}
