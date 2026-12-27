import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:http/http.dart' as http;

import '../../core/providers.dart';
import '../sections/menu_layout.dart';
import 'help_markdown.dart';
import 'help_models.dart';
import 'help_search.dart';

/// `ledgerd` serves the help pages from `engine/docs/help/`, embedded into the
/// binary, so the web client and the Linux desktop client get the same pages.
abstract interface class HelpSource {
  /// `GET /help/index.json`.
  Future<List<HelpPageMeta>> index();

  /// `GET /help/<id>.md`.
  Future<String> page(String id);

  /// `GET /help/synonyms.yaml`; `null` when the server has none.
  Future<Map<String, String>?> synonyms();
}

/// The help could not be loaded; [message] is for the user.
class HelpUnavailable implements Exception {
  const HelpUnavailable(this.message);

  final String message;

  @override
  String toString() => message;
}

class HttpHelpSource implements HelpSource {
  HttpHelpSource({required this.base, required this.client});

  final Uri base;
  final http.Client client;

  static const _timeout = Duration(seconds: 15);

  Uri _uri(String path) {
    var p = base.path;
    while (p.endsWith('/')) {
      p = p.substring(0, p.length - 1);
    }
    return base.replace(path: '$p/help/$path');
  }

  Future<http.Response> _get(String path) async {
    try {
      return await client.get(_uri(path)).timeout(_timeout);
    } on TimeoutException {
      throw const HelpUnavailable('Сервер не відповів на запит довідки');
    } on Object {
      throw const HelpUnavailable(
        'Сервер обліку недоступний, довідку не завантажено',
      );
    }
  }

  @override
  Future<List<HelpPageMeta>> index() async {
    final r = await _get('index.json');
    if (r.statusCode == 404) {
      throw const HelpUnavailable(
        'Цей сервер ще не віддає «Можливості програми». Запустіть новішу '
        'версію ledgerd.',
      );
    }
    if (r.statusCode != 200) {
      throw HelpUnavailable('Довідка недоступна (HTTP ${r.statusCode})');
    }
    try {
      return parseHelpIndex(jsonDecode(utf8.decode(r.bodyBytes)));
    } on FormatException {
      throw const HelpUnavailable('Сервер повернув зміст довідки з помилкою');
    }
  }

  @override
  Future<String> page(String id) async {
    final r = await _get('${Uri.encodeComponent(id)}.md');
    if (r.statusCode == 404) {
      throw HelpUnavailable('Сторінки довідки «$id» немає');
    }
    if (r.statusCode != 200) {
      throw HelpUnavailable(
        'Сторінка довідки недоступна (HTTP ${r.statusCode})',
      );
    }
    return utf8.decode(r.bodyBytes, allowMalformed: true);
  }

  @override
  Future<Map<String, String>?> synonyms() async {
    try {
      final r = await _get('synonyms.yaml');
      if (r.statusCode != 200) return null;
      final map = parseSynonyms(utf8.decode(r.bodyBytes, allowMalformed: true));
      return map.isEmpty ? null : map;
    } on HelpUnavailable {
      return null;
    }
  }
}

final helpSourceProvider = Provider<HelpSource>(
  (ref) => HttpHelpSource(
    base: ref.watch(serverUrlProvider),
    client: ref.watch(httpClientProvider),
  ),
);

/// Table of contents, sorted by `order`.
final helpIndexProvider = FutureProvider<List<HelpPageMeta>>(
  (ref) => ref.watch(helpSourceProvider).index(),
);

/// Parsed page [id].
final helpDocumentProvider = FutureProvider.family<HelpDocument, String>((
  ref,
  id,
) async {
  final source = ref.watch(helpSourceProvider);
  final index = await ref.watch(helpIndexProvider.future);
  final meta = index.where((p) => p.id == id).firstOrNull;
  return parseHelpDocument(
    id,
    menuPaths(await source.page(id)),
    indexMeta: meta,
  );
});

/// Search over all pages; they are loaded once, in parallel, on the first
/// search (≈20 pages).
final helpSearchProvider = FutureProvider<HelpSearch>((ref) async {
  final index = await ref.watch(helpIndexProvider.future);
  final synonyms = await ref.watch(helpSourceProvider).synonyms();
  final docs = await Future.wait([
    for (final p in index)
      ref
          .watch(helpDocumentProvider(p.id).future)
          .then<HelpDocument?>((d) => d, onError: (Object _) => null),
  ]);
  return HelpSearch([
    for (final d in docs)
      if (d != null) HelpSearchDoc.of(d),
  ], synonyms: synonyms ?? defaultHelpSynonyms);
});
