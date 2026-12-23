import 'package:oblik/features/help/help_markdown.dart';
import 'package:oblik/features/help/help_models.dart';
import 'package:oblik/features/help/help_source.dart';

/// In-memory help pages served like `ledgerd` does (`/help/index.json`,
/// `/help/<id>.md`). Pages are raw Markdown with the YAML front matter.
class FakeHelpSource implements HelpSource {
  FakeHelpSource([this.pages = const {}, this.synonymMap]);

  final Map<String, String> pages;
  final Map<String, String>? synonymMap;
  final requested = <String>[];

  @override
  Future<List<HelpPageMeta>> index() async {
    final list = [
      for (final e in pages.entries) parseHelpDocument(e.key, e.value).meta,
    ]..sort((a, b) => a.order.compareTo(b.order));
    return list;
  }

  @override
  Future<String> page(String id) async {
    requested.add(id);
    final p = pages[id];
    if (p == null) throw HelpUnavailable('Сторінки довідки «$id» немає');
    return p;
  }

  @override
  Future<Map<String, String>?> synonyms() async => synonymMap;
}

/// Help source of a server that does not serve `/help` yet.
class MissingHelpSource implements HelpSource {
  @override
  Future<List<HelpPageMeta>> index() async => throw const HelpUnavailable(
    'Цей сервер ще не віддає «Можливості програми». Запустіть новішу '
    'версію ledgerd.',
  );

  @override
  Future<String> page(String id) => index().then((_) => '');

  @override
  Future<Map<String, String>?> synonyms() async => null;
}
