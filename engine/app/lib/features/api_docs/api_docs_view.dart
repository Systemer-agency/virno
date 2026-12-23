import '../../core/json.dart';
import '../../core/models/api_docs.dart';
import '../../core/models/api_schema.dart';
import '../../core/models/server_enums.g.dart';
import 'api_docs_routes.dart';

/// What the pages of «Опис API» are built from: the field trees of a method and
/// of a schema, and the methods and recipes around a method. These are pure
/// functions over the responses of `api.method` and `api.schema`, so the
/// completeness test against a live server builds every page the way the screen
/// does (`integration_api/api_docs_test.dart`).

/// How one thing relates to the method or the schema of a page.
enum ApiRelationKind {
  requires('Перед цим'),
  next('Далі'),
  inverse('Зворотна дія'),
  preview('Перегляд без запису'),
  guide('Рецепт'),
  documentCommand('Команда форми документа'),
  sameEntity('Та сама сутність'),
  bodyMethod('Метод'),
  command('Команда форми'),
  basedOn('Вводиться на підставі'),
  formMethod('Метод форми'),
  explains('Пояснює числа документа');

  const ApiRelationKind(this.label);

  final String label;
}

/// A method, a recipe or a type of the model related to the page.
class ApiRelation {
  const ApiRelation({
    required this.kind,
    required this.target,
    required this.location,
    this.summary = '',
  });

  final ApiRelationKind kind;

  /// A method name, a recipe topic or a type code.
  final String target;
  final String summary;

  /// The address of the page of [target].
  final String location;
}

/// The page of a method.
class ApiMethodView {
  ApiMethodView(this.doc) {
    final builder = SchemaBuilder.ofComponents(doc.components);
    params = builder.params(doc.params);
    final r = JsonReader(doc.result);
    result = [
      builder.root(
        r.stringOr('name', 'result'),
        doc.result['schema'],
        title: r.optString('summary'),
      ),
      ...builder.tables(doc.tables),
    ];
    unresolved = {...builder.unresolved};
    relations = _relationsOf(doc);
  }

  final ApiMethodDoc doc;

  /// The params: one root per param.
  late final List<SchemaNode> params;

  /// The result and the tables it describes.
  late final List<SchemaNode> result;

  /// The schemas the trees link to instead of showing, because the response did
  /// not carry them: the `api.schema` `ref` of each.
  late final Set<String> unresolved;

  /// What comes before and after the method, its recipes, the documents that
  /// have it as a command and the methods of the same entity.
  late final List<ApiRelation> relations;

  static List<ApiRelation> _relationsOf(ApiMethodDoc doc) {
    final summaries = {for (final r in doc.related) r.name: r.summary};
    ApiRelation method(ApiRelationKind kind, String name) => ApiRelation(
      kind: kind,
      target: name,
      summary: summaries[name] ?? '',
      location: ApiDocsRoutes.method(name),
    );
    final w = doc.workflow;
    final named = {...w.requires, ...w.next, ?w.inverse, ?w.preview};
    return [
      for (final n in w.requires) method(ApiRelationKind.requires, n),
      for (final n in w.next) method(ApiRelationKind.next, n),
      if (w.inverse case final n?) method(ApiRelationKind.inverse, n),
      if (w.preview case final n?) method(ApiRelationKind.preview, n),
      for (final topic in w.guides)
        ApiRelation(
          kind: ApiRelationKind.guide,
          target: topic,
          location: ApiDocsRoutes.guide(topic),
        ),
      for (final type in doc.documentCommand)
        ApiRelation(
          kind: ApiRelationKind.documentCommand,
          target: type,
          location: ApiDocsRoutes.schema(ApiSchemaKind.doc.ref(type)),
        ),
      for (final r in doc.related)
        if (!named.contains(r.name)) method(ApiRelationKind.sameEntity, r.name),
    ];
  }
}

/// The page of a schema.
class ApiSchemaView {
  ApiSchemaView(this.doc) {
    final builder = SchemaBuilder.ofComponents(doc.components);
    final fields = builder.fields(doc.schema);
    // A schema that is not an object (a named scalar, a list) is one row.
    nodes = fields.isNotEmpty
        ? fields
        : [builder.root(doc.ref.split(':').last, doc.schema)];
    unresolved = {...builder.unresolved};
    relations = _relationsOf(doc);
  }

  final ApiSchemaDoc doc;
  late final List<SchemaNode> nodes;
  late final Set<String> unresolved;

  /// The methods that take or return the body, the commands of a document
  /// form and the types a document is entered on the basis of.
  late final List<ApiRelation> relations;

  static List<ApiRelation> _relationsOf(ApiSchemaDoc doc) {
    final commands = {for (final c in doc.commands) c.method: c.label};
    final formMethods = doc.kind == ApiSchemaKind.regform;
    return [
      for (final m in doc.related)
        ApiRelation(
          kind: commands.containsKey(m.name)
              ? ApiRelationKind.command
              : formMethods
              ? ApiRelationKind.formMethod
              : ApiRelationKind.bodyMethod,
          target: m.name,
          summary: switch (commands[m.name]) {
            final label? when label.isNotEmpty => '$label — ${m.summary}',
            _ => m.summary,
          },
          location: ApiDocsRoutes.method(m.name),
        ),
      for (final type in doc.basedOn)
        ApiRelation(
          kind: ApiRelationKind.basedOn,
          target: type,
          location: ApiDocsRoutes.schema(ApiSchemaKind.doc.ref(type)),
        ),
    ];
  }
}

/// The purposes `api.schema` accepts for a `ref` of [kind], the default first:
/// a document is saved or posted, a catalog item is an item or a group. Empty
/// if the kind has a single form.
List<(String, String)> schemaPurposes(ApiSchemaKind kind) => switch (kind) {
  ApiSchemaKind.doc => [
    (ApiSchemaPurpose.save.wire, 'Для запису'),
    (ApiSchemaPurpose.post.wire, 'Для проведення'),
  ],
  ApiSchemaKind.catalog => [
    (ApiSchemaPurpose.item.wire, 'Елемент'),
    (ApiSchemaPurpose.group.wire, 'Група'),
  ],
  _ => const [],
};
