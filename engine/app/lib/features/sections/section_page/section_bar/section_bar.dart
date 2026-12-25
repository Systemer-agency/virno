import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/models/sections.dart';
import '../../../../core/ui/actions/page_back_keys/page_back_keys.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/tab_order.dart';

/// The row under the title of a section's page, in place of a standing column
/// «Усе в розділі»: the button that opens the whole index over the page, and the
/// reports of the section the user starred, one click away.
///
/// The index opens over [child] (the blocks of the page). A tap beside it, Esc,
/// the system «назад», the button again and choosing an entry close it; the
/// keyboard goes into it when it opens and back to the button when it closes.
class SectionBar extends StatefulWidget {
  const SectionBar({
    super.key,
    required this.section,
    required this.favourites,
    required this.onOpen,
    required this.index,
    required this.onShown,
    required this.order,
    required this.child,
  });

  final SectionInfo section;

  /// Codes of the favourite reports of every section.
  final List<String> favourites;

  /// Opens a starred report.
  final ValueChanged<SectionItem> onOpen;

  /// The index, built while it is open.
  final Widget Function(BuildContext context, double width) index;

  /// Puts the keyboard into the index, once it has been laid out.
  final VoidCallback onShown;

  /// The place of the row and of the index in the Tab order of the page.
  final double order;

  final Widget child;

  @override
  State<SectionBar> createState() => SectionBarState();
}

class SectionBarState extends State<SectionBar> {
  final _button = FocusNode(debugLabel: 'section-bar');
  final _panel = FocusScopeNode(debugLabel: 'section-index-panel');

  /// The system «назад» layer while the index is open.
  BackLayer? _layer;

  bool _open = false;

  /// Whether the index is open over the page.
  bool get isOpen => _open;

  @override
  void dispose() {
    _layer?.close();
    _button.dispose();
    _panel.dispose();
    super.dispose();
  }

  void open() {
    if (_open) return;
    _layer ??= BackLayers.open(onBack: close);
    setState(() => _open = true);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_open) return;
      _panel.requestFocus();
      widget.onShown();
    });
  }

  /// Closes the index; [navigates] means another page is coming
  /// ([BackLayer.close]). The keyboard, if it was in the index, goes back to
  /// the button.
  void close({bool navigates = false}) {
    if (!_open) return;
    _layer?.close(navigates: navigates);
    _layer = null;
    if (_panel.hasFocus) _button.requestFocus();
    setState(() => _open = false);
  }

  KeyEventResult _onKey(FocusNode _, KeyEvent event) {
    if (event is KeyDownEvent &&
        event.logicalKey == LogicalKeyboardKey.escape &&
        _open) {
      close();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final favourites = [
      for (final i in widget.section.items)
        if (i.kind == MenuItemKind.report && widget.favourites.contains(i.code))
          i,
    ];
    final hasReports = widget.section.items.any(
      (i) => i.kind == MenuItemKind.report,
    );
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: _onKey,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          TabOrder.part(
            widget.order,
            Padding(
              padding: const EdgeInsets.fromLTRB(
                DsPage.gutter,
                DsSpace.xs,
                DsPage.gutter,
                DsSpace.sm,
              ),
              child: Wrap(
                spacing: DsSpace.sm,
                runSpacing: DsSpace.sm,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  withSemanticsId(
                    'action:ws-index-toggle',
                    OutlinedButton.icon(
                      key: const Key('ws-index-toggle'),
                      focusNode: _button,
                      onPressed: _open ? close : open,
                      iconAlignment: IconAlignment.end,
                      icon: Icon(
                        _open ? DsIcons.chevronUp : DsIcons.chevronDown,
                      ),
                      label: const Text('Усе в розділі'),
                    ),
                  ),
                  for (final item in favourites)
                    withSemanticsId(
                      'action:ws-fav-${item.code}',
                      TextButton.icon(
                        key: Key('ws-fav-${item.code}'),
                        onPressed: () {
                          close(navigates: true);
                          widget.onOpen(item);
                        },
                        icon: const Icon(DsIcons.starred),
                        label: Text(item.label),
                      ),
                    ),
                  if (favourites.isEmpty && hasReports)
                    Text(
                      'Позначте звіт зірочкою — він з’явиться тут.',
                      key: const Key('ws-fav-hint'),
                      style: DsText.captionMuted(context),
                    ),
                ],
              ),
            ),
          ),
          Expanded(
            child: Stack(
              children: [
                Positioned.fill(
                  child: ExcludeSemantics(
                    excluding: _open,
                    child: widget.child,
                  ),
                ),
                if (_open) ...[
                  Positioned.fill(
                    child: GestureDetector(
                      key: const Key('ws-index-scrim'),
                      behavior: HitTestBehavior.opaque,
                      onTap: close,
                      child: ColoredBox(
                        color: Theme.of(context).colorScheme.scrim
                            .withValues(alpha: DsOpacity.scrim),
                      ),
                    ),
                  ),
                  Positioned.fill(
                    child: TabOrder.part(widget.order, _panelOf()),
                  ),
                ],
              ],
            ),
          ),
        ],
      ),
    );
  }

  /// The card with the index, as high as its entries, scrolling in a window too
  /// low for them.
  Widget _panelOf() => LayoutBuilder(
    builder: (context, box) => Align(
      alignment: Alignment.topCenter,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(
          DsPage.gutter,
          0,
          DsPage.gutter,
          DsPage.gutter,
        ),
        child: DsEnter(
          child: FocusScope(
            node: _panel,
            child: Card(
              key: const Key('ws-contents'),
              margin: EdgeInsets.zero,
              clipBehavior: Clip.antiAlias,
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(DsWorkspace.indexPadding),
                child: widget.index(
                  context,
                  box.maxWidth -
                      2 * DsPage.gutter -
                      2 * DsWorkspace.indexPadding,
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
