/// Saved report variants (`report.variant.*`, the engine): parameter variants
/// of every ready-made report (`PARAMS`) and the specs of the reports that have
/// their own variant spec (`BUILDER`, the report builder). The API is in
/// `features/reports/variants_api.dart`.
library;

import '../json.dart';
import 'meta.dart';
import 'server_enums.g.dart';

String? _nonEmpty(String? s) => s == null || s.trim().isEmpty ? null : s;

/// A saved variant in a list (`report.variant.list`).
class VariantInfo {
  const VariantInfo({
    required this.id,
    required this.name,
    required this.report,
    this.kind = ReportVariantKind.builder,
    this.description = '',
    this.folder = '',
    this.section,
    this.template,
    this.version = 1,
    this.deletionMark = false,
    this.isDefault = false,
    this.updatedAt,
    this.updatedByName,
  });

  factory VariantInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VariantInfo(
      id: r.requireString('id'),
      name: r.stringOr('name', ''),
      kind:
          ReportVariantKind.parse(r.optString('kind')) ??
          ReportVariantKind.builder,
      report: r.stringOr('report', ''),
      description: r.stringOr('description', ''),
      folder: r.stringOr('folder', ''),
      section: _nonEmpty(r.optString('section')),
      template: _nonEmpty(r.optString('template')),
      version: r.intOr('version', 1),
      deletionMark: r.boolOr('deletionMark', false),
      isDefault: r.boolOr('isDefault', false),
      updatedAt: r.optString('updatedAt'),
      updatedByName: r.optString('updatedByName'),
    );
  }

  final String id;
  final String name;

  /// [ReportVariantKind.builder] (the spec of a report with its own variant
  /// spec, such as the report builder) or [ReportVariantKind.params] (the
  /// parameters of a ready-made report).
  final ReportVariantKind kind;

  /// The code of the report the variant belongs to.
  final String report;
  final String description;
  final String folder;
  final String? section;
  final String? template;
  final int version;
  final bool deletionMark;
  final bool isDefault;
  final String? updatedAt;
  final String? updatedByName;

  bool get isBuilder => kind == ReportVariantKind.builder;
}

/// A problem found when a stored spec is checked against the current metadata.
typedef SpecProblem = ({String path, String message});

/// A variant with its spec and the parameters of its form
/// (`report.variant.get` / `report.variant.save`).
class VariantFull {
  const VariantFull({
    required this.info,
    required this.spec,
    this.params = const [],
    this.problems = const [],
  });

  factory VariantFull.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VariantFull(
      info: VariantInfo.fromJson(json),
      spec: deepCopyMap(r.mapOr('spec')),
      params: [for (final p in r.mapList('params')) FieldMeta.fromJson(p)],
      problems: [
        for (final p in r.mapList('problems'))
          (
            path: JsonReader(p).stringOr('path', ''),
            message: JsonReader(p).stringOr('message', ''),
          ),
      ],
    );
  }

  final VariantInfo info;

  /// The spec of a `BUILDER` variant; `{params, withInterval}` of a variant
  /// of parameters.
  final JsonMap spec;
  final List<FieldMeta> params;
  final List<SpecProblem> problems;

  String get id => info.id;
}

/// What `report.variant.save` writes.
class VariantDraft {
  const VariantDraft({
    this.id,
    this.version,
    this.kind = ReportVariantKind.builder,
    required this.report,
    required this.name,
    this.description = '',
    this.folder = '',
    this.section,
    required this.spec,
    this.template,
  });

  final String? id;
  final int? version;
  final ReportVariantKind kind;
  final String report;
  final String name;
  final String description;
  final String folder;
  final String? section;
  final JsonMap spec;
  final String? template;

  JsonMap toJson() => {
    'id': ?id,
    'version': ?(id == null ? null : version),
    'kind': kind.wire,
    'report': report,
    'name': name,
    if (description.isNotEmpty) 'description': description,
    if (folder.isNotEmpty) 'folder': folder,
    'section': ?section,
    'spec': spec,
    'template': ?template,
  };
}

/// A version of a variant (`report.variant.listVersions`), newest first.
class VariantVersion {
  const VariantVersion({
    required this.version,
    required this.action,
    required this.name,
    this.changedAt,
    this.changedByName,
    this.spec = const {},
  });

  factory VariantVersion.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VariantVersion(
      version: r.intOr('version', 0),
      action: r.stringOr('action', ''),
      name: r.stringOr('name', ''),
      changedAt: r.optString('changedAt'),
      changedByName: r.optString('changedByName'),
      spec: deepCopyMap(r.mapOr('spec')),
    );
  }

  final int version;
  final String action;
  final String name;
  final String? changedAt;
  final String? changedByName;
  final JsonMap spec;

  /// Ukrainian name of [action].
  String get actionLabel => switch (ReportVariantAction.parse(action)) {
    ReportVariantAction.save => 'Збережено',
    ReportVariantAction.markDeleted => 'Позначено на вилучення',
    ReportVariantAction.unmarkDeleted => 'Знято позначку на вилучення',
    ReportVariantAction.import => 'Перенесено з браузера',
    null => action,
  };
}

/// A parameter variant that an earlier version kept in the browser, before
/// variants were stored in the database (the items of `report.variant.import`).
class LocalVariant {
  const LocalVariant({
    required this.report,
    required this.name,
    required this.params,
    this.withInterval = false,
  });

  final String report;
  final String name;
  final JsonMap params;
  final bool withInterval;

  JsonMap toJson() => {
    'report': report,
    'name': name,
    'params': params,
    'withInterval': withInterval,
  };
}

/// One moved variant: its id and the new name when the old one was taken.
typedef VariantImportResult = ({String name, String id, String? renamedTo});
