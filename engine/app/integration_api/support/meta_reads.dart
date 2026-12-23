// The separate `meta.*` methods of the server, for the suite that checks them
// against the client models. The client itself reads the metadata of the build
// only from `meta.model` (`metaModelProvider`); the server keeps the separate
// methods for the API and the agents.
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/closing/closing_api.dart';
import 'package:oblik/features/closing/closing_models.dart';

extension SeparateMetaReads on LedgerApi {
  Future<List<JsonMap>> _list(String method, [JsonMap? params]) async => [
    for (final e in asJsonList(await rpc.call(method, params), method))
      asJsonMap(e, method),
  ];

  /// `meta.model` as the client reads it (its value).
  Future<MetaModel> model() async =>
      MetaModel.fromJson(asJsonMap((await metaModel()).value, 'meta.model'));

  Future<List<CatalogTypeMeta>> catalogTypes() async => [
    for (final j in await _list('meta.catalogTypes'))
      CatalogTypeMeta.fromJson(j),
  ];

  Future<List<DocumentTypeMeta>> documentTypes() async => [
    for (final j in await _list('meta.documentTypes'))
      DocumentTypeMeta.fromJson(j),
  ];

  Future<List<ReportMeta>> reports() async => [
    for (final j in await _list('meta.reports')) ReportMeta.fromJson(j),
  ];

  Future<List<SubcontoKind>> subcontoKinds() async => [
    for (final j in await _list('meta.subcontoKinds')) SubcontoKind.fromJson(j),
  ];

  Future<List<PolicyOptionMeta>> policyOptions({bool core = true}) async => [
    for (final j in await _list(
      'meta.policyOptions',
      core ? null : const {'core': false},
    ))
      PolicyOptionMeta.fromJson(j),
  ];
}

extension SeparateClosingSteps on ClosingApi {
  /// `meta.closingSteps` in execution order (the client reads them from
  /// the model: `closingStepsMetaProvider`).
  Future<List<ClosingStepDef>> steps() async => [
    for (final s in asJsonList(
      await rpc.call('meta.closingSteps'),
      'meta.closingSteps',
    ))
      ClosingStepDef.fromJson(asJsonMap(s, 'meta.closingSteps')),
  ]..sort((a, b) => a.order.compareTo(b.order));
}
