import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/models/sections.dart';
import '../../../../core/models/server_enums.g.dart';
import '../../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../../core/ui/async_view/async_view.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/input_mode/finger_long_press/finger_long_press.dart';
import '../../../../core/ui/page_frame/compact_window.dart';
import '../workspace_focus.dart';

/// The tile tone by the signal's urgency: overdue is red, within a deadline's
/// horizon is amber, work to do is neutral.
StatusTone signalTone(DiagnosticSeverity s) => switch (s) {
  DiagnosticSeverity.error => StatusTone.error,
  DiagnosticSeverity.warning => StatusTone.warning,
  DiagnosticSeverity.info => StatusTone.neutral,
};

/// The «Потребує уваги» block of a section's workplace: a tile for every signal
/// with something to attend to. The light numbers come first, heavy signals add
/// their tiles once counted ([SectionSignals.counting]), and nothing waits for
/// the whole block. Signals without a tile (counted to zero or still being
/// counted) are named in one quiet line under the tiles, so no empty tile waits
/// for a number only to disappear on a zero. If all are zero, a single «Усе
/// гаразд» line says what was checked. Up to [DsWorkspace.signalsShown] tiles,
/// with the rest behind «Ще N». A failed signal keeps its tile with the reason
/// and its own «Повторити»; if the whole call fails, the block shows a compact
/// error and the other blocks keep working.
///
/// Below phone width ([DsBreakpoint.phone]) the tiles are rows in one column,
/// each with a chevron; a long press of a finger on a row opens its menu:
/// «Відкрити», «Що рахує цей показник».
class AttentionBlock extends StatefulWidget {
  const AttentionBlock({
    super.key,
    required this.signals,
    required this.value,
    required this.onOpen,
    required this.onRetry,
    required this.onRetryAll,
    required this.onExplain,
    this.refreshing = false,
    this.onLeave,
  });

  /// The section's signals in their order (with the names from the menu).
  final List<SignalInfo> signals;

  /// The numbers from the server.
  final AsyncValue<SectionSignals> value;
  final ValueChanged<SignalValue> onOpen;

  /// «Повторити» of one tile.
  final ValueChanged<String> onRetry;

  /// «Повторити» of the whole block.
  final VoidCallback onRetryAll;

  /// Shift+F1 and «ⓘ» of a tile.
  final ValueChanged<SignalInfo> onExplain;

  /// Whether the numbers shown are being recounted; a quiet line under the
  /// title says so.
  final bool refreshing;
  final void Function({required bool up})? onLeave;

  @override
  State<AttentionBlock> createState() => AttentionBlockState();
}

class AttentionBlockState extends State<AttentionBlock> {
  final _focus = RovingFocus('workspace-signals');
  bool _all = false;

  /// Moves keyboard focus to the tile where Tab stops; `false` if there is no
  /// tile.
  bool focus({bool last = false}) => _focus.focus(last: last);

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      const SectionTitle('Потребує уваги', key: Key('ws-attention-title')),
      BusyBar(busy: widget.refreshing, fade: true),
      const SizedBox(height: DsWorkspace.titleGap - BusyBar.height),
      if (widget.value case AsyncValue(hasValue: false, hasError: false))
        _firstCount(context)
      else
        CompactAsync<SectionSignals>(
          value: widget.value,
          onRetry: widget.onRetryAll,
          data: _tiles,
        ),
    ],
  );

  /// Before the first response: empty space for one row of tiles, with the
  /// «Рахується…» line only when the response is slow ([DsLoadingDelay]). The
  /// numbers are kept for the session, so this is seen once per section.
  Widget _firstCount(BuildContext context) => SizedBox(
    key: const Key('ws-first-count'),
    height: CompactWindow.of(context)
        ? DsWorkspace.touchRow
        : DsWorkspace.signalLineHeight,
    child: DsLoadingDelay(
      child: Align(
        alignment: AlignmentDirectional.topStart,
        child: _countingLine(widget.signals),
      ),
    ),
  );

  Widget _tiles(SectionSignals data) {
    bool counted(SignalInfo s) => data.values.containsKey(s.code);
    final shown = [
      for (final s in widget.signals)
        // A zero is not shown, nor is a signal the server did not count (it is
        // not for the user to see); a signal being recounted keeps its tile or
        // its place in the line (Ctrl+Shift+F5, returning to the section).
        if (data.failed.containsKey(s.code) ||
            (data.values[s.code]?.count ?? 0) > 0)
          s,
    ];
    final counting = [
      for (final s in widget.signals)
        if (!shown.contains(s) && !counted(s) && data.counting.contains(s.code))
          s,
    ];
    // The signals counted to zero go into one quiet line under the tiles, not
    // separate tiles («без нулів на пів екрана»).
    final zero = [
      for (final s in widget.signals)
        if (!shown.contains(s) && counted(s)) s,
    ];
    if (shown.isEmpty) {
      return counting.isEmpty ? _allGood() : _countingLine(counting);
    }
    return LayoutBuilder(
      builder: (context, box) {
        final phone = DsBreakpoint.isPhone(box.maxWidth);
        // Auto-fill: the sheet takes as many columns as the width holds, but no
        // more than there are lines, all equally wide.
        final columns = phone
            ? 1
            : CellGrid.fitting(
                box.maxWidth,
                DsWorkspace.signalLineMinWidth,
                gap: CellTiles.gap,
              ).clamp(1, shown.length);
        final limit = phone
            ? DsWorkspace.signalsPhone
            : columns * DsWorkspace.signalRows;
        final visible = _all || shown.length <= limit
            ? shown
            : shown.take(limit).toList();
        final more = shown.length - visible.length;
        _focus.keep(visible.length);
        return Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onKeyEvent: (_, e) => _focus.onKey(
            e,
            count: visible.length,
            columns: columns,
            onLeave: widget.onLeave,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              CellTiles(
                columns: columns,
                children: [
                  for (final (i, s) in visible.indexed)
                    _tile(s, data, _focus.node(i), row: phone),
                ],
              ),
              if (more > 0 || zero.isNotEmpty || counting.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: DsSpace.xs),
                  child: Row(
                    children: [
                      if (more > 0)
                        keyedAction(
                          TextButton(
                            key: const Key('ws-signals-more'),
                            onPressed: () => setState(() => _all = true),
                            child: Text('Ще $more'),
                          ),
                        ),
                      if (zero.isNotEmpty || counting.isNotEmpty)
                        Expanded(
                          child: _restLine(zero, counting, after: more > 0),
                        ),
                    ],
                  ),
                ),
            ],
          ),
        );
      },
    );
  }

  static String _names(List<SignalInfo> signals) =>
      [for (final s in signals) '«${s.label}»'].join(', ');

  /// «✓ Без зауважень: «…», «…». Рахується: «…»»: the signals counted to zero
  /// and those still being counted, in one line under the tiles (the whole list
  /// is in its tooltip).
  Widget _restLine(
    List<SignalInfo> zero,
    List<SignalInfo> counting, {
    required bool after,
  }) {
    final scheme = Theme.of(context).colorScheme;
    final text = [
      if (zero.isNotEmpty) 'Без зауважень: ${_names(zero)}',
      if (counting.isNotEmpty) 'Рахується: ${_names(counting)}',
    ].join('. ');
    return Tooltip(
      message: text,
      child: Padding(
        padding: EdgeInsetsDirectional.only(
          start: after ? DsSpace.md : DsSpace.xs,
          top: DsSpace.xs,
          bottom: DsSpace.xs,
        ),
        child: Row(
          key: const Key('ws-signals-zero'),
          children: [
            if (zero.isEmpty)
              Icon(
                DsIcons.hourglass,
                color: scheme.onSurfaceVariant,
                size: DsSize.iconSm,
              )
            else
              const CheckMark(size: DsSize.iconSm),
            const SizedBox(width: DsSpace.sm),
            Expanded(
              child: Text(
                text,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: DsText.captionMuted(context),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _tile(
    SignalInfo s,
    SectionSignals data,
    FocusNode node, {
    required bool row,
  }) {
    // A tile being counted again keeps the number it showed; a failed one keeps
    // its reason.
    final value = data.values[s.code];
    final failure = data.failed[s.code];
    final tile = SignalTile(
      key: Key('ws-signal-${s.code}'),
      label: value?.label ?? s.label,
      count: failure == null ? value?.count : null,
      text: value?.text,
      tone: signalTone(value?.severity ?? DiagnosticSeverity.info),
      failure: failure,
      explain: s.explain,
      onExplain: s.explain == null ? null : () => widget.onExplain(s),
      onRetry: () => widget.onRetry(s.code),
      onPressed: value?.target == null ? null : () => widget.onOpen(value!),
      focusNode: node,
      semanticsId: 'tile:signal.${s.code}',
      row: row,
    );
    // A finger's or a pen's alone: the mouse held on a tile still opens it, its
    // menu is «ⓘ» and Shift+F1.
    return FingerLongPress(
      onLongPressStart: (d) => _menu(context, s, value, d.globalPosition),
      child: tile,
    );
  }

  /// The menu of a tile under a finger held on it (a mouse has «ⓘ» and
  /// Shift+F1, and a click opens): «Відкрити», «Що рахує цей показник».
  void _menu(
    BuildContext context,
    SignalInfo s,
    SignalValue? value,
    Offset position,
  ) {
    final open = value?.target == null ? null : () => widget.onOpen(value!);
    final explain = s.explain == null ? null : () => widget.onExplain(s);
    if (open == null && explain == null) return;
    unawaited(
      showEntryMenu(
        context,
        position: position,
        entries: [
          ActionMenuEntry(
            id: 'ws-signal-open',
            label: 'Відкрити',
            icon: DsIcons.open,
            onPressed: open,
          ),
          ActionMenuEntry(
            id: 'ws-signal-explain',
            label: 'Що рахує цей показник',
            icon: DsIcons.info,
            onPressed: explain,
          ),
        ],
      ),
    );
  }

  Widget _allGood() => _blockLine(
    key: const Key('ws-all-good'),
    mark: const CheckMark(size: DsSize.iconMd),
    title: 'Усе гаразд',
    rest: widget.signals.isEmpty
        ? ''
        : '. Перевірено: ${_names(widget.signals)}',
  );

  /// «Рахується: «…», «…»»: signals with no number yet.
  Widget _countingLine(List<SignalInfo> counting) => _blockLine(
    key: const Key('ws-counting'),
    mark: StatusGlyph(
      DsIcons.hourglass,
      color: Theme.of(context).colorScheme.onSurfaceVariant,
      size: DsSize.iconMd,
    ),
    title: 'Рахується',
    rest: counting.isEmpty ? '' : ': ${_names(counting)}',
  );

  /// The single line shown for a block that has no tile.
  Widget _blockLine({
    required Key key,
    required Widget mark,
    required String title,
    required String rest,
  }) {
    // One line in a wider window, the whole list in its tooltip; a phone reads
    // it whole.
    final phone = CompactWindow.of(context);
    final line = Text.rich(
      TextSpan(
        children: [
          TextSpan(text: title, style: DsText.strong(context)),
          TextSpan(text: rest, style: DsText.muted(context)),
        ],
      ),
      maxLines: phone ? null : 1,
      overflow: phone ? null : TextOverflow.ellipsis,
    );
    return Row(
      key: key,
      children: [
        mark,
        const SizedBox(width: DsSpace.md),
        Expanded(
          child: phone ? line : Tooltip(message: '$title$rest', child: line),
        ),
      ],
    );
  }
}
