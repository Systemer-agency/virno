import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../../core/ui/async_view/async_view.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../../../core/ui/page_frame/page_frame.dart';
import '../../help_book.dart';
import '../../help_markdown.dart';
import '../../help_models.dart';
import '../../help_search.dart';
import '../../help_source.dart';
import '../help_page.dart';

/// A single search through the help: «Можливості програми» is searched by the
/// client ([helpSearchProvider], which works before login too) and the book of
/// accounting rules by the server ([bookSearchProvider]), in two parts with
/// their titles and counts, the five best of each with «Показати всі»: in one
/// list ordered by score, the many equal scores of «Можливості програми» would
/// bury the book, and book hits arriving later would move the cards under the
/// keyboard. Every hit also names its part. The state of the book (searching,
/// no login, an older server, a failure) is shown at the top of its part; the
/// hits of the open page come first.
///
/// Keys: ↓ / Enter from the search go to the first hit ([focusNode]); ↑ ↓ go to
/// the previous / next hit or fragment ([ArrowFocus]); Enter opens it.
class HelpSearchResults extends ConsumerStatefulWidget {
  const HelpSearchResults({
    super.key,
    required this.query,
    required this.onOpen,
    required this.focusNode,
    this.onBack,
    this.actions = const [],
    this.current,
  });

  /// The page that is open: its hits first in their part.
  final String? current;
  final String query;
  final void Function(String id, {String? anchor}) onOpen;

  /// The list's focus node: when it gets the keyboard, it puts it on the first
  /// hit.
  final FocusScopeNode focusNode;

  /// «Назад» of the help (`PageFrame.onBack`): the search is closed first.
  final VoidCallback? onBack;

  /// «Вперед» of the help, when there is a page to go forward to.
  final List<Widget> actions;

  @override
  ConsumerState<HelpSearchResults> createState() => _HelpSearchResultsState();
}

class _HelpSearchResultsState extends ConsumerState<HelpSearchResults> {
  /// How many hits of a part are shown before «Показати всі».
  static const _first = 5;

  /// The parts shown whole.
  final _whole = <HelpPart>{};

  Widget _featuresFailed(Object error) => _Failed(
    key: const Key('help-search-features-error'),
    error: error is HelpUnavailable ? UserError(error.message) : error,
    onRetry: () => ref.invalidate(helpSearchProvider),
  );

  /// A part of the results: its title with the count, its state, its best
  /// hits and «Показати всі».
  List<Widget> _group(HelpPart part, List<HelpHit> hits, List<Widget> state) {
    if (hits.isEmpty && state.isEmpty) return const [];
    final whole = _whole.contains(part) || hits.length <= _first;
    final shown = whole ? hits : hits.take(_first).toList();
    return [
      Padding(
        padding: const EdgeInsets.only(top: DsSpace.md, bottom: DsSpace.sm),
        child: SectionTitle(
          hits.isEmpty ? part.label : '${part.label} — ${hits.length}',
          key: Key('help-search-part-${part.name}'),
        ),
      ),
      ...state,
      for (final h in shown) ...[
        _HitCard(hit: h, onOpen: widget.onOpen),
        const SizedBox(height: DsSpace.md),
      ],
      if (!whole)
        Align(
          alignment: AlignmentDirectional.centerStart,
          child: TextButton(
            key: Key('help-search-all-${part.name}'),
            onPressed: () => setState(() => _whole.add(part)),
            child: Text('Показати всі (${hits.length})'),
          ),
        ),
    ];
  }

  @override
  void initState() {
    super.initState();
    widget.focusNode.addListener(_toFirst);
  }

  @override
  void didUpdateWidget(HelpSearchResults old) {
    super.didUpdateWidget(old);
    if (old.focusNode != widget.focusNode) {
      old.focusNode.removeListener(_toFirst);
      widget.focusNode.addListener(_toFirst);
    }
  }

  @override
  void dispose() {
    widget.focusNode.removeListener(_toFirst);
    super.dispose();
  }

  /// The list itself got the keyboard (↓ of the search): onto the first
  /// hit.
  void _toFirst() {
    final node = widget.focusNode;
    if (node.hasPrimaryFocus) node.nextFocus();
  }

  @override
  Widget build(BuildContext context) {
    final query = widget.query;
    final features = ref.watch(helpSearchProvider);
    final canSearch = helpTokens(query).isNotEmpty;
    // Searches the book only when the server provides it (a module of another
    // edition brings it); without it the results are those of «Можливості
    // програми» alone.
    final hasBook = ref.watch(bookIndexProvider).value is BookReady;
    final book = canSearch && hasBook
        ? ref.watch(bookSearchProvider(query))
        : null;
    final featureHits = features.value?.search(query) ?? const <HelpHit>[];
    final found = book?.value;
    final bookHits = found is BookFound ? found.hits : const <HelpHit>[];
    final current = widget.current;
    // The hits of the page that is open first in their part (Ctrl+F on a
    // page looks for a word there first).
    List<HelpHit> own(List<HelpHit> hits) => [
      ...hits.where((h) => h.id == current),
      ...hits.where((h) => h.id != current),
    ];
    final featureList = own(featureHits);
    final bookList = own(bookHits);
    final bookLoading = book != null && book.isLoading;

    // The state of the book is shown at the top of its part, not under every
    // hit of «Можливості програми»; its hits appear under its own title, so
    // nothing already shown moves when they arrive.
    final bookState = <Widget>[
      if (bookLoading)
        const _Line(
          key: Key('help-search-book-loading'),
          text:
              'Пошук в облікових правилах… Перший пошук після запуску '
              'сервера може тривати до хвилини.',
        )
      else if (book != null && book.hasError)
        _Failed(
          key: const Key('help-search-book-error'),
          error: book.error!,
          prefix: 'Пошук в облікових правилах не вдався: ',
          onRetry: () => ref.invalidate(bookSearchProvider(query)),
        )
      else if (found case BookSearchUnavailable(:final message))
        _Line(key: const Key('help-search-book-note'), text: message)
      else if (found case BookFound(:final hits, :final total)
          when total > hits.length)
        _Line(
          key: const Key('help-search-book-more'),
          text:
              'Показано ${hits.length} найкращих сторінок із $total — '
              'уточніть запит.',
        ),
    ];

    final Widget body;
    if (features.isLoading && featureList.isEmpty && bookList.isEmpty) {
      body = const LoadingIndicator(label: 'Завантаження сторінок для пошуку…');
    } else if (featureList.isEmpty && bookList.isEmpty && !bookLoading) {
      body = ListView(
        padding: DsPage.body,
        children: [
          if (features.hasError) _featuresFailed(features.error!),
          ...bookState,
          EmptyState(
            icon: DsIcons.searchOff,
            message: canSearch
                ? 'За запитом «${_short(query)}» нічого не знайдено. Перевірте '
                      'написання або введіть початок слова: «накладн», '
                      '«амортиз», номер рахунку (281) чи пункту норми '
                      '(14.1.36).'
                : 'Введіть хоча б дві літери чи цифри поспіль.',
          ),
        ],
      );
    } else {
      final bookCount = bookLoading
          ? 'шукаю…'
          : found is BookFound
          ? '${found.total}'
          : '—';
      body = ListView(
        key: const Key('help-search-results'),
        padding: DsPage.body,
        children: [
          Text(
            hasBook
                ? '${HelpPart.features.label}: ${featureList.length} · '
                      '${HelpPart.book.label}: $bookCount'
                : '${HelpPart.features.label}: ${featureList.length}',
            key: const Key('help-search-summary'),
            style: DsText.muted(context),
          ),
          ..._group(
            HelpPart.features,
            featureList,
            features.hasError ? [_featuresFailed(features.error!)] : const [],
          ),
          if (hasBook) ..._group(HelpPart.book, bookList, bookState),
        ],
      );
    }
    return PageFrame(
      title: 'Пошук: ${_short(query)}',
      onBack: widget.onBack,
      actions: widget.actions,
      child: FocusScope(
        node: widget.focusNode,
        child: ArrowFocus(order: ArrowFocusOrder.reading, child: body),
      ),
    );
  }
}

/// [query] as it is shown: a long one (a page pasted into the search) is
/// cut.
String _short(String query) =>
    query.length <= 80 ? query : '${query.substring(0, 80)}…';

class _Failed extends StatelessWidget {
  const _Failed({
    super.key,
    required this.error,
    required this.onRetry,
    this.prefix = '',
  });

  final Object error;
  final VoidCallback onRetry;
  final String prefix;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: DsSpace.sm),
    child: NoticeBanner(
      tone: StatusTone.error,
      text: '$prefix${describeError(error)}',
      details: errorDetailsOf(error),
      actions: [TextButton(onPressed: onRetry, child: const Text('Повторити'))],
    ),
  );
}

class _Line extends StatelessWidget {
  const _Line({super.key, required this.text});

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: DsSpace.sm),
    child: Text(text, style: DsText.muted(context)),
  );
}

class _HitCard extends StatelessWidget {
  const _HitCard({required this.hit, required this.onOpen});

  final HelpHit hit;
  final void Function(String id, {String? anchor}) onOpen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return TitledCard(
      key: Key('help-hit-${hit.id}'),
      title: hit.title,
      subtitle: hit.part.label,
      onTap: () => onOpen(hit.id),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final s in hit.snippets)
            InkWell(
              onTap: () => onOpen(hit.id, anchor: s.anchor),
              child: Padding(
                padding: const EdgeInsets.only(top: DsSpace.sm),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (s.heading != null)
                      Text(
                        helpHeadingLabel(s.heading!),
                        style: theme.textTheme.labelMedium?.copyWith(
                          color: theme.colorScheme.primary,
                        ),
                      ),
                    Text.rich(helpHighlighted(context, s)),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}
