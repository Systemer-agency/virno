import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_exception.dart';
import '../auth/auth_controller.dart';
import 'help_markdown.dart';
import 'help_models.dart';
import 'help_search.dart';

/// The book of accounting rules in the help (`docs/accounting/`: how the
/// program keeps the books, with every rule its tests check and its entries,
/// balances, reports and norms). `ledgerd` embeds it and serves it only to a
/// signed-in user, through the methods `help.page.list`, `help.page.get` and
/// `help.search`. «Можливості програми» stay on `GET /help/…` ([HelpSource]),
/// which the login screen reads too.
///
/// Ids: `book` (its first page), `book/<area>` (an area: `book/trade`) and
/// `book/<area>/<part>` (an area's rules split into parts:
/// `book/trade/trade-1`).
const bookRootId = 'book';

/// Whether [id] names a page of the book, not of «Можливості програми».
bool isBookPage(String? id) =>
    id != null && (id == bookRootId || id.startsWith('$bookRootId/'));

/// A book page as listed in its table of contents.
class BookPageMeta {
  const BookPageMeta({
    required this.id,
    required this.title,
    this.parent,
    this.partNumber,
    this.partCount,
  });

  factory BookPageMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BookPageMeta(
      id: r.requireString('id'),
      title: r.stringOr('title', r.requireString('id')),
      parent: r.optString('parent'),
      partNumber: r.optInt('partNumber'),
      partCount: r.optInt('partCount'),
    );
  }

  final String id;
  final String title;

  /// A part's number in its series and the number of parts («частина 2 з 11»),
  /// as the server gives them; `null` if the page is not part of a series (or
  /// with an older server: then the title is read, [naturalParts]).
  final int? partNumber;
  final int? partCount;

  /// The page this one is a part of: `book` for an area, the area for a
  /// part of its rules; `null` for `book`.
  final String? parent;

  /// An area of the book (a page right under its first page).
  bool get isArea => parent == bookRootId;
}

/// What the client knows about the book.
sealed class BookIndex {
  const BookIndex();
}

/// The pages of the book in the order of its contents.
final class BookReady extends BookIndex {
  BookReady(this.pages);

  final List<BookPageMeta> pages;

  late final Map<String, BookPageMeta> _byId = {for (final p in pages) p.id: p};

  BookPageMeta? page(String id) => _byId[id];

  /// The first page of the book (`book`), if the server has it.
  BookPageMeta? get root => _byId[bookRootId];

  /// The areas in the order of the first page.
  Iterable<BookPageMeta> get areas => pages.where((p) => p.isArea);

  /// The pages whose parent is [id] (the parts of an area), with numbered parts
  /// in numeric order («частина 2 з 11» before «частина 10 з 11») regardless of
  /// the order the list arrived in ([naturalParts]).
  Iterable<BookPageMeta> childrenOf(String id) =>
      naturalParts(pages.where((p) => p.parent == id).toList());

  /// The area [id] belongs to: itself, or the parent of a part.
  BookPageMeta? areaOf(String id) {
    final p = _byId[id];
    if (p == null) return null;
    if (p.isArea) return p;
    final parent = p.parent == null ? null : _byId[p.parent!];
    return parent != null && parent.isArea ? parent : null;
  }

  /// [p]'s title without its area's title in front of it: the part «Торгівля і
  /// розрахунки … — Торгівля, частина 1 з 6 (…)» is «Торгівля, частина 1 з 6
  /// (…)» under its area in the contents.
  String shortTitle(BookPageMeta p) {
    final area = p.isArea ? null : areaOf(p.id);
    if (area == null) return p.title;
    final prefix = '${area.title} — ';
    if (!p.title.startsWith(prefix)) return p.title;
    final rest = p.title.substring(prefix.length);
    // Capitalizes the rest: «… — частина 1 з 6» becomes «Частина 1 з 6» under
    // its area.
    return rest.isEmpty ? rest : rest[0].toUpperCase() + rest.substring(1);
  }
}

final _partNo = RegExp(r'^(.*?)частина (\d+) з (\d+)');

/// [pages] with each run of parts of one series sorted by part number; the
/// other pages and the place of each run stay as they came. The numbers are the
/// server's `partNumber` / `partCount`: a run is the next `partCount` pages
/// with that count whose numbers are 1…`partCount`. With an older server that
/// does not send them, the title is used («…, частина N з M»: the same words
/// before «частина» and the same M).
List<BookPageMeta> naturalParts(List<BookPageMeta> pages) {
  if (pages.any((p) => p.partNumber != null)) {
    final out = <BookPageMeta>[];
    for (var i = 0; i < pages.length;) {
      final count = pages[i].partCount;
      if (count != null && count > 0 && i + count <= pages.length) {
        final run = pages.sublist(i, i + count);
        final numbers = {for (final p in run) p.partNumber};
        final whole =
            run.every((p) => p.partCount == count) &&
            numbers.length == count &&
            numbers.every((n) => n != null && n >= 1 && n <= count);
        if (whole) {
          out.addAll(run..sort((a, b) => a.partNumber! - b.partNumber!));
          i += count;
          continue;
        }
      }
      out.add(pages[i]);
      i++;
    }
    return out;
  }
  String? series(BookPageMeta p) {
    final m = _partNo.firstMatch(p.title);
    return m == null ? null : '${m[1]}|${m[3]}';
  }

  int number(BookPageMeta p) => int.parse(_partNo.firstMatch(p.title)![2]!);
  final out = <BookPageMeta>[];
  for (var i = 0; i < pages.length;) {
    final s = series(pages[i]);
    var j = i + 1;
    if (s != null) {
      while (j < pages.length && series(pages[j]) == s) {
        j++;
      }
      out.addAll(pages.sublist(i, j)..sort((a, b) => number(a) - number(b)));
    } else {
      out.add(pages[i]);
    }
    i = j;
  }
  return out;
}

/// The book cannot be read right now; [message] tells the accountant why.
final class BookUnavailable extends BookIndex {
  const BookUnavailable(this.message, {this.signedOut = false});

  final String message;

  /// The reason is the login: the book opens after it.
  final bool signedOut;
}

/// The book's message before login.
const bookSignedOutMessage =
    'Облікові правила відкриваються після входу в базу.';

/// The message for a server that does not provide the book.
const bookOldServerMessage =
    'Ця версія сервера ще не віддає облікові правила. Оновіть програму до '
    'новішої версії.';

/// The message for a server build without the book.
const bookMissingMessage =
    'У цій збірці сервера облікових правил немає: «Можливості програми» '
    'працюють як завжди.';

/// Whether the book's methods may be called now: they need a session (without
/// one they fail with 1007), so nothing calls them before login.
final bookReachableProvider = Provider<bool>((ref) {
  final phase = ref.watch(authProvider.select((a) => a.phase));
  return phase == AuthPhase.open || phase == AuthPhase.signedIn;
});

BookIndex? _unavailableOf(RpcException e) => switch (e.code) {
  RpcErrorCode.methodNotFound => const BookUnavailable(bookOldServerMessage),
  RpcErrorCode.auth when e.isSessionLost => const BookUnavailable(
    bookSignedOutMessage,
    signedOut: true,
  ),
  _ => null,
};

/// `help.page.list {part: BOOK}`. Never an error for a state the accountant
/// cannot change by «Повторити» (no login, an older server, a build
/// without the book): those are [BookUnavailable].
final bookIndexProvider = FutureProvider<BookIndex>((ref) async {
  if (!ref.watch(bookReachableProvider)) {
    return const BookUnavailable(bookSignedOutMessage, signedOut: true);
  }
  try {
    final result = await ref.watch(rpcProvider).call('help.page.list', {
      'part': HelpPart.book.wire,
    });
    final pages = [
      for (final p in JsonReader(asJsonMap(result)).mapList('pages'))
        BookPageMeta.fromJson(p),
    ];
    if (pages.isEmpty) return const BookUnavailable(bookMissingMessage);
    return BookReady(pages);
  } on RpcException catch (e) {
    return _unavailableOf(e) ?? (throw e);
  }
});

/// A book page as far as it has loaded: `help.page.get` sends a text over 32 КБ
/// in parts of whole lines (`next` → `from`), and the largest page is ≈ 490 КБ.
/// The first part already carries the [headings] of the whole page, so the
/// contents and the anchors are known before the rest arrives.
class BookPage {
  const BookPage({
    required this.id,
    required this.title,
    required this.markdown,
    required this.headings,
    required this.size,
    required this.received,
    required this.complete,
    this.error,
  }) : signedOut = false;

  /// The page before login: nothing is requested from the server (the book's
  /// methods need a session).
  const BookPage.signedOut(this.id)
    : title = '',
      markdown = '',
      headings = const [],
      size = 0,
      received = 0,
      complete = true,
      error = null,
      signedOut = true;

  final String id;
  final String title;

  /// Before login ([BookPage.signedOut]): no text and nothing requested.
  final bool signedOut;

  /// The Markdown received so far (whole lines).
  final String markdown;
  final List<HelpHeading> headings;

  /// The size of the whole page in bytes.
  final int size;

  /// The bytes received so far.
  final int received;

  /// The last part has come.
  final bool complete;

  /// A later part failed: what came is shown, with this error.
  final Object? error;

  /// The share of the page received, 0…1.
  double get progress =>
      complete || size <= 0 ? 1 : (received / size).clamp(0, 1).toDouble();
}

/// The parts of page [id], in order from the first, each shown as soon as it
/// arrives (the page does not wait for the whole 490 КБ). A failure on the
/// first part is the page's error; on a later part it goes into
/// [BookPage.error], alongside what has arrived. Before login nothing is
/// requested ([BookPage.signedOut]), however the page was opened (the contents,
/// a search hit, its address, «Назад» after the session ended); after login the
/// page loads itself. It is dropped when no page shows it, so a page read
/// before a logout does not stay in memory to be shown without a session.
final bookPageProvider = StreamProvider.autoDispose.family<BookPage, String>((
  ref,
  id,
) async* {
  if (!ref.watch(bookReachableProvider)) {
    yield BookPage.signedOut(id);
    return;
  }
  final rpc = ref.watch(rpcProvider);
  final text = StringBuffer();
  var from = 0;
  var received = 0;
  BookPage? last;
  while (true) {
    final Object? result;
    try {
      result = await rpc.call('help.page.get', {
        'id': id,
        if (from > 0) 'from': from,
      });
    } on Object catch (e) {
      if (last == null) rethrow;
      yield BookPage(
        id: id,
        title: last.title,
        markdown: last.markdown,
        headings: last.headings,
        size: last.size,
        received: last.received,
        complete: false,
        error: e,
      );
      return;
    }
    final r = JsonReader(asJsonMap(result));
    final part = r.stringOr('markdown', '');
    if (from > 0 && !text.toString().endsWith('\n')) text.writeln();
    text.write(part);
    received += utf8.encoder.convert(part).length;
    final next = r.optInt('next');
    last = BookPage(
      id: id,
      title: r.stringOr('title', id),
      markdown: text.toString(),
      headings:
          last?.headings ??
          [for (final h in r.mapList('headings')) HelpHeading.fromJson(h)],
      size: r.intOr('size', 0),
      received: received,
      complete: next == null || next <= from,
    );
    yield last;
    if (last.complete) return;
    from = next!;
  }
});

/// What `help.search {query, part: BOOK}` found.
sealed class BookSearch {
  const BookSearch();
}

final class BookFound extends BookSearch {
  const BookFound(this.hits, this.total);

  final List<HelpHit> hits;

  /// The number of pages found; [hits] are the first of them.
  final int total;
}

final class BookSearchUnavailable extends BookSearch {
  const BookSearchUnavailable(this.message);

  final String message;
}

/// The longest query `help.search` accepts.
const bookQueryMax = 200;

/// How many pages of the book a search shows.
const bookSearchLimit = 20;

/// The book is searched on the server (the client cannot hold the 150 pages, 25
/// МБ) with the same rules as [HelpSearch] (words, weights, BAS synonyms), so
/// its hits go into one list with those of «Можливості програми» (two parts of
/// one list, `HelpSearchResults`).
final bookSearchProvider = FutureProvider.autoDispose
    .family<BookSearch, String>((ref, query) async {
      if (!ref.watch(bookReachableProvider)) {
        return const BookSearchUnavailable(
          'Облікові правила шукаються після входу в базу.',
        );
      }
      // `help.search` accepts a query of at most 200 characters (1001 beyond
      // that), so a page pasted into the search box is not sent.
      if (query.length > bookQueryMax) {
        return const BookSearchUnavailable(
          'Облікові правила шукаються за запитом до $bookQueryMax знаків — '
          'скоротіть запит.',
        );
      }
      final Object? result;
      try {
        result = await ref.watch(rpcProvider).call('help.search', {
          'query': query,
          'part': HelpPart.book.wire,
          'limit': bookSearchLimit,
        });
      } on RpcException catch (e) {
        if (e.code == RpcErrorCode.methodNotFound) {
          return const BookSearchUnavailable(bookOldServerMessage);
        }
        rethrow;
      }
      final r = JsonReader(asJsonMap(result));
      final hits = [for (final h in r.mapList('hits')) bookHitOf(h)];
      return BookFound(hits, r.intOr('total', hits.length));
    });

/// A hit of `help.search`: its excerpts carry the found words in `**…**`.
HelpHit bookHitOf(JsonMap json) {
  final r = JsonReader(json);
  return HelpHit(
    id: r.requireString('id'),
    title: r.stringOr('title', r.requireString('id')),
    score: r.intOr('score', 0),
    part: HelpPart.book,
    snippets: [
      for (final e in r.mapList('excerpts'))
        snippetOfMarked(
          JsonReader(e).stringOr('text', ''),
          anchor: JsonReader(e).optString('anchor'),
          heading: JsonReader(e).optString('heading'),
        ),
    ],
  );
}

/// [marked], with `**word**` around the found words, becomes the text without
/// the marks plus the ranges of those words.
HelpSnippet snippetOfMarked(String marked, {String? anchor, String? heading}) {
  final text = StringBuffer();
  final highlights = <(int, int)>[];
  var at = 0;
  for (final m in RegExp(r'\*\*(.+?)\*\*').allMatches(marked)) {
    text.write(marked.substring(at, m.start));
    final start = text.length;
    text.write(m[1]);
    highlights.add((start, text.length));
    at = m.end;
  }
  text.write(marked.substring(at));
  return HelpSnippet(
    text: text.toString(),
    highlights: highlights,
    anchor: anchor,
    heading: heading,
  );
}

/// The anchor that `help.page.get` gives a book heading (`anchor_of` in
/// `engine/crates/server/src/help/mod.rs`, built as GitHub builds them, so that
/// links between book pages lead there): lower case; letters, digits and `_`
/// are kept, a space or `-` becomes one `-`, and the rest is dropped
/// (`` `trade/sale-advance` `` → `tradesale-advance`).
String bookAnchorOf(String text) {
  final out = StringBuffer();
  var lastDash = false;
  for (final c in text.trim().toLowerCase().split('')) {
    if (_anchorChar.hasMatch(c)) {
      out.write(c);
      lastDash = false;
    } else if ((c.trim().isEmpty || c == '-') && !lastDash && out.isNotEmpty) {
      out.write('-');
      lastDash = true;
    }
  }
  var s = out.toString();
  while (s.endsWith('-')) {
    s = s.substring(0, s.length - 1);
  }
  return s;
}

final _anchorChar = RegExp(r'^[\p{L}\p{N}_]$', unicode: true);

/// A book page's blocks: [splitBlocks] with the server's anchors, that is the
/// [headings] of `help.page.get` in text order, or else [bookAnchorOf] with
/// `-2`, `-3` for repeats.
List<HelpBlock> bookBlocks(String markdown, List<HelpHeading> headings) {
  final blocks = splitBlocks(markdown);
  final used = <String>{};
  var n = 0;
  return [
    for (final b in blocks)
      if (b.heading case final h?)
        HelpBlock(
          heading: HelpHeading(
            level: h.level,
            text: h.text,
            anchor: () {
              final server = n < headings.length ? headings[n] : null;
              n++;
              if (server != null && server.text == h.text) {
                used.add(server.anchor);
                return server.anchor;
              }
              final base = bookAnchorOf(h.text);
              var unique = base;
              for (var i = 2; used.contains(unique); i++) {
                unique = '$base-$i';
              }
              used.add(unique);
              return unique;
            }(),
          ),
          body: b.body,
        )
      else
        b,
  ];
}
