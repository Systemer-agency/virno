import 'package:material_ui/material_ui.dart';

import '../../core/models/api_docs.dart';
import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import 'api_docs_view.dart';

/// What a module adds to a schema page of «Опис API» whose kind the program
/// shows only as fields (`apiSchemaView.on('<prefix>', …)`, with the prefix of
/// the `ref`: `calcRule`): a tab before the fields that reads the schema
/// extension, the names of the tabs and the relations the extension names.
/// Without a part, the page shows the fields, the relations of the body and the
/// specification.
final class ApiSchemaPart {
  const ApiSchemaPart({
    required this.tab,
    required this.tabKey,
    required this.fieldsTab,
    required this.applies,
    required this.build,
    required this.relations,
    required this.specWhat,
    required this.specNote,
  });

  /// The label of the tab and its key (`api-schema-tab-<…>`).
  final String tab;
  final Key tabKey;

  /// The label of the fields tab.
  final String fieldsTab;

  /// Whether the schema carries what the part reads (a schema from an older
  /// server may not).
  final bool Function(ApiSchemaDoc doc) applies;

  /// The tab itself; [focusNode] is the focus node of the page body.
  final Widget Function(
    BuildContext context,
    ApiSchemaDoc doc,
    FocusNode? focusNode,
  )
  build;

  /// The methods, the types and the recipes the extension names.
  final List<ApiRelation> Function(ApiSchemaDoc doc) relations;

  /// How the «Специфікація (JSON)» tab describes the JSON, and its note.
  final String specWhat;
  final String Function(String fieldsTab) specNote;
}

/// The parts of the schema pages (`ApiSchemaPart`).
const apiSchemaView = Slot<ApiSchemaPart>('apiDocs.schema');

/// The part [modules] add to the page of [doc]: the first one for its kind that
/// applies; `null` means the fields alone.
ApiSchemaPart? apiSchemaPartOf(ActiveModules modules, ApiSchemaDoc doc) {
  for (final part in modules.of(apiSchemaView, doc.kind.prefix)) {
    if (part.applies(doc)) return part;
  }
  return null;
}
