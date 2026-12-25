import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../ds/ds.dart';
import '../error_view/error_view.dart';
import '../typed_ahead.dart';

/// Renders an [AsyncValue] with consistent loading and error states, for a page
/// or panel that fills its space («Стани, банери, статуси»). [compact] gives
/// the error the compact form; for a small block inside a card or page use
/// [CompactAsync].
///
/// The first load leaves the space empty and shows a spinner only after
/// [DsDuration.loadingDelay] ([LoadingIndicator]); the data replaces either one
/// immediately ([DsDataSwitcher]). A reload keeps the data on screen.
class AsyncView<T> extends StatelessWidget {
  const AsyncView({
    super.key,
    required this.value,
    required this.data,
    this.onRetry,
    this.compact = false,
    this.loadingLabel,
  });

  final AsyncValue<T> value;
  final Widget Function(T data) data;
  final VoidCallback? onRetry;
  final bool compact;

  /// The text under the indicator saying what is being done, for a response
  /// that takes seconds (a year of statements). `null` for an ordinary read,
  /// which shows none.
  final String? loadingLabel;

  @override
  Widget build(BuildContext context) {
    final (state, child) = value.when(
      skipLoadingOnReload: true,
      data: (d) => (AsyncState.data, data(d)),
      error: (e, _) => (
        AsyncState.error,
        ErrorPanel(error: e, onRetry: onRetry, compact: compact),
      ),
      loading: () =>
          (AsyncState.loading, LoadingIndicator(label: loadingLabel)),
    );
    return DsDataSwitcher(state: state, child: child);
  }
}

/// What an [AsyncView] shows ([DsDataSwitcher]).
enum AsyncState { loading, error, data }

/// [AsyncView] for a small block: a dashboard card, a page section, a list in a
/// dialog. While loading it keeps [minHeight], with a small spinner after
/// [DsDuration.loadingDelay] ([CompactLoading]), so the block does not jump. An
/// error shows as the compact [ErrorPanel] with «Повторити». The data replaces
/// the placeholder immediately.
class CompactAsync<T> extends StatelessWidget {
  const CompactAsync({
    super.key,
    required this.value,
    required this.data,
    this.onRetry,
    this.minHeight = CompactLoading.defaultHeight,
    this.padding = EdgeInsets.zero,
  });

  final AsyncValue<T> value;
  final Widget Function(T data) data;
  final VoidCallback? onRetry;
  final double minHeight;

  /// The room around the error: on a sheet whose data (a table) reaches its
  /// edges.
  final EdgeInsetsGeometry padding;

  @override
  Widget build(BuildContext context) {
    final (state, child) = value.when(
      skipLoadingOnReload: true,
      data: (d) => (AsyncState.data, data(d)),
      error: (e, _) => (
        AsyncState.error,
        Padding(
          padding: padding,
          child: ErrorPanel(error: e, onRetry: onRetry, compact: true),
        ),
      ),
      loading: () => (AsyncState.loading, CompactLoading(height: minHeight)),
    );
    return DsDataSwitcher(state: state, child: child);
  }
}

/// Loading state of a page or panel: a centered spinner with an optional
/// [label] («Формування звіту…») under it. Both show only after
/// [DsDuration.loadingDelay] ([DsLoadingDelay]), so a quick response replaces
/// an empty space without a flashing spinner.
///
/// While it is in the tree and nothing else holds the keyboard (whether shown
/// yet or not), what is typed is kept for the field the page focuses once
/// loaded ([TypedWhileLoading]; e.g. a form opened by Ins and a date typed
/// immediately). It gives the keys away as soon as the data replaces it.
class LoadingIndicator extends StatefulWidget {
  const LoadingIndicator({super.key, this.label});

  final String? label;

  @override
  State<LoadingIndicator> createState() => _LoadingIndicatorState();
}

class _LoadingIndicatorState extends State<LoadingIndicator> {
  TypedWhileLoading? _typed;
  bool _joined = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_joined) return;
    _joined = true;
    _typed = TypedWhileLoading.join(context);
  }

  // The page has its data: what was typed goes to its field now.
  @override
  void dispose() {
    _typed?.leave();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Center(
    child: DsLoadingDelay(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          const DsSpinner(size: DsSize.iconXl),
          if (widget.label case final label?) ...[
            const SizedBox(height: DsSpace.lg),
            Text(label, style: DsText.muted(context)),
          ],
        ],
      ),
    ),
  );
}

/// Loading state of a small block (a dashboard card, a list in a dialog, an
/// opening picker): a small spinner centered in [height], shown only after
/// [DsDuration.loadingDelay] ([DsLoadingDelay]). The block keeps its height
/// either way.
class CompactLoading extends StatelessWidget {
  const CompactLoading({super.key, this.height = defaultHeight});

  /// Room a small block keeps while it loads.
  static const double defaultHeight = 48;

  /// `null` fills the parent (a dialog body).
  final double? height;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: height,
    child: const Center(child: DsLoadingDelay(child: DsSpinner())),
  );
}

/// Neutral empty-state message: a quiet icon on its mark, the text under it.
///
/// [dense] is the empty state of a grid (a list, a document table, a
/// report): one muted line without the icon, so that it fits the two rows
/// a grid sized by its rows keeps for it (`DsGrid.emptyStateRows`). A grid with
/// room for it ([roomFrom]) shows the icon as well.
class EmptyState extends StatelessWidget {
  const EmptyState({
    super.key,
    required this.message,
    this.icon = DsIcons.inbox,
    this.action,
    this.dense = false,
  });

  final String message;
  final IconData icon;
  final Widget? action;
  final bool dense;

  /// The height of a grid body from which its empty state has the icon.
  static const double roomFrom = 200;

  @override
  Widget build(BuildContext context) {
    final mark = IconMark(icon, size: DsSize.iconMarkLg);
    final text = Text(
      message,
      style: DsText.muted(context),
      textAlign: TextAlign.center,
    );
    if (dense) {
      final line = Wrap(
        alignment: WrapAlignment.center,
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: DsSpace.md,
        children: [text, ?action],
      );
      return LayoutBuilder(
        builder: (context, box) => Center(
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: DsSpace.lg,
              vertical: DsSpace.xs,
            ),
            child: box.maxHeight.isFinite && box.maxHeight >= roomFrom
                ? Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      mark,
                      const SizedBox(height: DsSpace.lg),
                      line,
                    ],
                  )
                : line,
          ),
        ),
      );
    }
    // If the space is shorter than the state (a phone page in landscape), it
    // scrolls instead of overflowing; with enough room the scroll view takes
    // the size of the state, which stays centred.
    return Center(
      child: SingleChildScrollView(
        primary: false,
        child: Padding(
          padding: const EdgeInsets.all(DsSpace.xxl),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              mark,
              const SizedBox(height: DsSpace.lg),
              text,
              if (action != null) ...[
                const SizedBox(height: DsSpace.lg),
                action!,
              ],
            ],
          ),
        ),
      ),
    );
  }
}
