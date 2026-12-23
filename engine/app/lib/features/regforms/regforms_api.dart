import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/session.dart';
import '../../core/models/server_enums.g.dart';
import 'regforms_models.dart';
import '../../core/session_epoch.dart';

/// Parameters of one package: the organization, the form, the period, the
/// state of the document and, for forms made per document, the document.
class RegRequest {
  const RegRequest({
    required this.org,
    required this.form,
    required this.period,
    this.state = RegformDocState.original,
    this.docId,
    this.params = const {},
  });

  final String org;
  final String form;
  final RegPeriod period;
  final RegformDocState state;
  final String? docId;

  /// Parameters of the form ([RegForm.params]): only the filled ones are sent.
  final JsonMap params;

  /// Two equal requests are the same package (the request is a key of
  /// [regBuildProvider]).
  @override
  bool operator ==(Object other) =>
      other is RegRequest && jsonEncode(other.toJson()) == jsonEncode(toJson());

  @override
  int get hashCode => jsonEncode(toJson()).hashCode;

  JsonMap toJson() {
    final p = {
      for (final e in params.entries)
        if (e.value != null && e.value != '') e.key: e.value,
    };
    return {
      'org': org,
      'form': form,
      'period': period.wire,
      'state': state.wire,
      'document': ?docId,
      if (p.isNotEmpty) 'params': p,
    };
  }
}

/// Methods of the regulated reports (`regforms.*`).
class RegformsApi {
  const RegformsApi(this.rpc);

  final Rpc rpc;

  /// Forms registered by the build's modules. With [org] and [year] each form
  /// also carries the organization's tax status in each of its periods of the
  /// year ([RegForm.taxStatus]). [area] is the tab a module's screen opens on:
  /// the server rejects the call (1007, «Немає доступу» with the reason) when
  /// the tab has forms but none the caller may view.
  Future<List<RegForm>> forms({String? org, int? year, String? area}) async => [
    for (final f in asJsonList(
      await rpc.call('regforms.form.list', {
        if (org != null && year != null) ...{'org': org, 'year': year},
        'area': ?area,
      }),
      'forms',
    ))
      RegForm.fromJson(asJsonMap(f)),
  ];

  /// Builds the package for viewing: files, XML, problems. Saves nothing.
  Future<RegBuild> build(RegRequest request) async => RegBuild.fromJson(
    asJsonMap(await rpc.call('regforms.preview', request.toJson()), 'build'),
  );

  /// Records the package of [built] (the build the accountant saw) in the
  /// journal and returns its file (one XML or a ZIP). The warning texts of
  /// [RegBuild.confirm] are sent as confirmed, and its [RegBuild.fingerprint]
  /// as the files seen: the server records the package only if every warning
  /// requiring confirmation that it finds now is among them and it builds the
  /// same files (a change since the preview is rejected with 1006).
  Future<RegDownload> export(RegRequest request, RegBuild built) async =>
      RegDownload.fromJson(
        asJsonMap(
          await rpc.call('regforms.export', {
            ...request.toJson(),
            if (built.confirm.isNotEmpty) 'confirmed': built.confirm,
            if (built.fingerprint.isNotEmpty) 'fingerprint': built.fingerprint,
          }),
          'export',
        ),
      );

  /// The journal of submissions, newest first.
  Future<List<RegSubmission>> submissions({
    required String org,
    String? form,
    int? year,
    String? docId,
    bool mainOnly = false,
  }) async => [
    for (final s in asJsonList(
      await rpc.call('regforms.submission.list', {
        'org': org,
        'form': ?form,
        'year': ?year,
        'document': ?docId,
        if (mainOnly) 'mainOnly': true,
      }),
      'list',
    ))
      RegSubmission.fromJson(asJsonMap(s)),
  ];

  /// The exported file of a submission, byte for byte.
  Future<RegDownload> download(String id) async => RegDownload.fromJson(
    asJsonMap(
      await rpc.call('regforms.submission.download', {'id': id}),
      'download',
    ),
  );

  /// Marks a package accepted or rejected by the DPS (receipt).
  Future<void> setStatus(
    String id,
    RegformStatus status, {
    String? note,
    String? filedOn,
    String? receipt,
  }) async {
    await rpc.call('regforms.submission.setStatus', {
      'id': id,
      'status': status.wire,
      if (note != null && note.trim().isNotEmpty) 'note': note.trim(),
      'filedOn': ?filedOn,
      if (receipt != null && receipt.trim().isNotEmpty)
        'receipt': receipt.trim(),
    });
  }

  /// Checks a file of any program by the embedded XSD of the DPS: the bytes
  /// of the file ([base64]: encoding, BOM and all) or its text ([xml]).
  Future<RegValidation> validate({
    String? base64,
    String? xml,
    String? fileName,
  }) async => RegValidation.fromJson(
    asJsonMap(
      await rpc.call('regforms.validate', {
        if (base64 != null) 'base64': base64 else 'xml': xml ?? '',
        'fileName': ?fileName,
      }),
      'validate',
    ),
  );
}

final regformsApiProvider = Provider<RegformsApi>(
  (ref) => RegformsApi(ref.watch(rpcProvider)),
);

/// The registered forms; empty when the server has no `regforms.*`.
final regFormsProvider = FutureProvider.autoDispose<List<RegForm>>((ref) async {
  keepForSession(ref);
  try {
    return await ref.watch(regformsApiProvider).forms();
  } on RpcException catch (e) {
    if (e.code == RpcErrorCode.methodNotFound) return const [];
    rethrow;
  }
});

/// The registered forms with the organization's tax status in their periods of
/// the year (keyed by `(org, year, area)`): «Звітність» uses the status to
/// decide which forms the organization files. It is re-read together with the
/// organizations, because posting a «Податковий статус» document or a new day
/// changes the status. `area` is the tab of a module's screen
/// ([RegformsApi.forms]).
final regFormsOfYearProvider = FutureProvider.autoDispose
    .family<List<RegForm>, (String, int, String?)>((ref, key) async {
      // The status of the periods changes with the documents of the status,
      // which re-read the organizations (`organizationsProvider`).
      await ref.watch(organizationsProvider.future);
      try {
        return await ref
            .watch(regformsApiProvider)
            .forms(org: key.$1, year: key.$2, area: key.$3);
      } on RpcException catch (e) {
        if (e.code == RpcErrorCode.methodNotFound) return const [];
        rethrow;
      }
    });

/// `regforms.preview` of a package, built from the books without saving
/// anything. «Сформувати» rebuilds it (`ref.invalidate`).
final regBuildProvider = FutureProvider.autoDispose
    .family<RegBuild, RegRequest>(
      (ref, request) => ref.watch(regformsApiProvider).build(request),
    );
