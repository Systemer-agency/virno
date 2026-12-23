import '../json.dart';
import 'meta.dart';

/// The whole application model from one call (`meta.model`): the same elements
/// the separate `meta.*` methods return. It depends only on the build, not on a
/// database; an organization's sections stay in `meta.sections`. The client
/// keeps it between sessions, keyed by its `etag` and the server's `metaHash`
/// (`metaModelProvider`); the model has no separate version.
class MetaModel {
  const MetaModel({
    this.json = const {},
    this.livrVersion = '',
    this.livrRules = const [],
    this.nationalCurrency = '',
    this.documentTypes = const [],
    this.catalogTypes = const [],
    this.reports = const [],
    this.subcontoKinds = const [],
    this.closingSteps = const [],
    this.policyOptions = const [],
    this.registers = const [],
    this.infoRegisters = const [],
    this.processors = const [],
    this.choicePredicates = const [],
  });

  factory MetaModel.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return MetaModel(
      json: json,
      livrVersion: r.stringOr('livrVersion', ''),
      livrRules: r.stringList('livrRules'),
      nationalCurrency: r.stringOr('nationalCurrency', ''),
      documentTypes: [
        for (final j in r.mapList('documentTypes'))
          DocumentTypeMeta.fromJson(j),
      ],
      catalogTypes: [
        for (final j in r.mapList('catalogTypes')) CatalogTypeMeta.fromJson(j),
      ],
      reports: [for (final j in r.mapList('reports')) ReportMeta.fromJson(j)],
      subcontoKinds: [
        for (final j in r.mapList('subcontoKinds')) SubcontoKind.fromJson(j),
      ],
      closingSteps: [
        for (final j in r.mapList('closingSteps')) ClosingStepMeta.fromJson(j),
      ],
      policyOptions: [
        for (final j in r.mapList('policyOptions'))
          PolicyOptionMeta.fromJson(j),
      ],
      registers: r.mapList('registers'),
      infoRegisters: r.mapList('infoRegisters'),
      processors: r.mapList('processors'),
      choicePredicates: r.mapList('choicePredicates'),
    );
  }

  /// The model as received from the server: each feature reads its own view of
  /// an element from it ([elements]).
  final JsonMap json;

  /// The elements [key] (`closingSteps`, `infoRegisters` …) as the server
  /// describes them.
  List<JsonMap> elements(String key) => JsonReader(json).mapList(key);

  /// Version of LIVR the server's rules are written for.
  final String livrVersion;

  /// Names of the LIVR rules the server uses.
  final List<String> livrRules;

  /// The ISO 4217 code of the national currency in which the database keeps its
  /// books (`nationalCurrency`): a predefined item of «Валюти». An amount with
  /// no currency, or with this one, is in the national currency.
  final String nationalCurrency;
  final List<DocumentTypeMeta> documentTypes;
  final List<CatalogTypeMeta> catalogTypes;
  final List<ReportMeta> reports;
  final List<SubcontoKind> subcontoKinds;
  final List<ClosingStepMeta> closingSteps;
  final List<PolicyOptionMeta> policyOptions;

  /// Accumulation registers, information registers, processors and choice
  /// predicates as the server describes them: the features that show them
  /// have their own models (`meta.sections`, `meta.infoRegisters`).
  final List<JsonMap> registers;
  final List<JsonMap> infoRegisters;
  final List<JsonMap> processors;
  final List<JsonMap> choicePredicates;

  DocumentTypeMeta? documentType(String code) {
    for (final t in documentTypes) {
      if (t.code == code) return t;
    }
    return null;
  }

  CatalogTypeMeta? catalogType(String code) {
    for (final t in catalogTypes) {
      if (t.code == code) return t;
    }
    return null;
  }

  /// The information register [code] as the server describes it.
  JsonMap? infoRegister(String code) {
    for (final r in infoRegisters) {
      if (r['code'] == code) return r;
    }
    return null;
  }

  ReportMeta? report(String code) {
    for (final r in reports) {
      if (r.code == code) return r;
    }
    return null;
  }
}

/// The hand-entry fields of a record of the information register [code] in
/// [model]: first the dimensions (a dimension with a reference is a reference
/// field with the choice the register declares, the server's `register:<code>`
/// form, [ChoiceForm.register]), then the value fields. The labels and choices
/// come from the model, not from the client.
List<FieldMeta> infoRegisterForm(MetaModel model, String code) {
  final register = JsonReader(model.infoRegister(code) ?? const {});
  return [
    for (final d in register.mapList('dims'))
      FieldMeta.fromJson({
        'name': d['name'],
        'label': d['label'],
        ...switch (d['refType']) {
          final String t when t != 'catalog' && t != 'document' => {
            'kind': FieldKind.ref.wire,
            'refType': t,
          },
          _ => {'kind': FieldKind.string.wire},
        },
        'choice': ?d['choice'],
      }),
    ...infoRegisterValues(model, code),
  ];
}

/// The value fields of the information register [code] of [model]: the
/// labels and the regimes come from the model, not from the client.
List<FieldMeta> infoRegisterValues(MetaModel model, String code) => [
  for (final f in JsonReader(
    model.infoRegister(code) ?? const {},
  ).mapList('values'))
    FieldMeta.fromJson(f),
];
