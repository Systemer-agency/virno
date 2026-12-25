import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';

// The enums for a page's status and the help part are generated.
export '../../core/models/server_enums.g.dart' show HelpPart, PageStatus;

/// The name, in the contents and on a search hit, of the help part a page
/// belongs to (`part` of `help.page.list`): «Можливості програми»
/// (`engine/docs/help/`, served over HTTP) or the book of accounting rules
/// (`docs/accounting/`, the methods `help.*`).
extension HelpPartLabel on HelpPart {
  String get label => switch (this) {
    HelpPart.features => 'Можливості програми',
    HelpPart.book => 'Облікові правила',
  };
}

/// The name of the status badge of a page ([PageStatus], front matter
/// `status`).
extension PageStatusLabel on PageStatus {
  String get label => switch (this) {
    PageStatus.ready => 'Реалізовано',
    PageStatus.partial => 'Частково',
    PageStatus.planned => 'Заплановано',
  };
}

/// The status of a page as its front matter and `/help/index.json` write it,
/// in lower case (`ready`, `partial`, `planned`, as `PageStatus::of` of the
/// server reads it); anything else is [PageStatus.ready].
PageStatus pageStatusOf(String? text) => switch (text) {
  'partial' => PageStatus.partial,
  'planned' => PageStatus.planned,
  _ => PageStatus.ready,
};

/// Heading of a page with its anchor (`{#doc-trade.sales_invoice}` or a slug).
class HelpHeading {
  const HelpHeading({
    required this.level,
    required this.text,
    required this.anchor,
  });

  factory HelpHeading.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HelpHeading(
      level: r.intOr('level', 2),
      text: r.stringOr('text', ''),
      anchor: r.stringOr('anchor', ''),
    );
  }

  final int level;
  final String text;
  final String anchor;
}

/// Entry of `GET /help/index.json`.
class HelpPageMeta {
  const HelpPageMeta({
    required this.id,
    required this.title,
    this.section,
    this.order = 1000,
    this.status = PageStatus.ready,
    this.orgKinds = const [],
    this.keywords = const [],
    this.modules = const [],
    this.headings = const [],
  });

  factory HelpPageMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HelpPageMeta(
      id: r.requireString('id'),
      title: r.stringOr('title', r.requireString('id')),
      section: r.optString('section'),
      order: r.intOr('order', 1000),
      status: pageStatusOf(r.optString('status')),
      orgKinds: r.stringList('orgKinds'),
      keywords: r.stringList('keywords'),
      modules: r.stringList('modules'),
      headings: [
        for (final h in r.mapList('headings')) HelpHeading.fromJson(h),
      ],
    );
  }

  final String id;
  final String title;

  /// Code of the business section the page describes (`meta.sections`).
  final String? section;
  final int order;
  final PageStatus status;

  /// `legal` / `fop`: whom the page concerns; empty means everyone.
  final List<String> orgKinds;
  final List<String> keywords;

  /// Backend modules of the page (for the automatic appendices).
  final List<String> modules;
  final List<HelpHeading> headings;

  /// Whether the page concerns an organization of [kind]. The front matter names
  /// the kinds as the code does (`legal`, `fop`), not as the API ([OrgKind.wire],
  /// `LEGAL`).
  bool concerns(OrgKind kind) =>
      orgKinds.isEmpty || orgKinds.contains(kind.name);

  HelpPageMeta merge(HelpPageMeta other) => HelpPageMeta(
    id: id,
    title: title.isNotEmpty ? title : other.title,
    section: section ?? other.section,
    order: order != 1000 ? order : other.order,
    status: status,
    orgKinds: orgKinds.isNotEmpty ? orgKinds : other.orgKinds,
    keywords: keywords.isNotEmpty ? keywords : other.keywords,
    modules: modules.isNotEmpty ? modules : other.modules,
    headings: headings.isNotEmpty ? headings : other.headings,
  );
}

/// Block of a page: a heading (absent for the text before the first
/// heading) followed by its Markdown body.
class HelpBlock {
  const HelpBlock({this.heading, required this.body});

  final HelpHeading? heading;
  final String body;
}

/// Parsed page: front matter merged into [meta], content split at headings.
class HelpDocument {
  const HelpDocument({required this.meta, required this.blocks});

  final HelpPageMeta meta;
  final List<HelpBlock> blocks;

  Iterable<HelpHeading> get headings =>
      blocks.map((b) => b.heading).whereType<HelpHeading>();
}
