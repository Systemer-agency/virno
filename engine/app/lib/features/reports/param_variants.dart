import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/report_variant.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/rpc/rpc_client.dart';
import 'report_prefs.dart';
import 'variants_api.dart';

/// A saved parameter set of a ready report, as the menu shows it: stored in the
/// database (`report.variant.*`, `kind: PARAMS`, shared by users, the default
/// one personal) or, if the server has no variants, in this browser.
class ParamVariant {
  const ParamVariant({
    required this.name,
    this.id,
    this.version = 1,
    this.isDefault = false,
    this.withInterval = false,
    this.params,
  });

  final String name;

  /// `null` for a variant stored in this browser.
  final String? id;
  final int version;
  final bool isDefault;
  final bool withInterval;

  /// Known for a local variant; a server variant is read when applied.
  final JsonMap? params;

  bool get onServer => id != null;
}

/// One report's variants and where they are stored.
class ParamVariants {
  const ParamVariants({required this.server, this.items = const []});

  /// Whether the database stores them (`report.variant.*`); otherwise the
  /// browser does.
  final bool server;
  final List<ParamVariant> items;

  ParamVariant? get defaultVariant =>
      items.where((v) => v.isDefault).firstOrNull;
}

/// Moves the variants the client kept in the browser into the database, once
/// (`report.variant.import`). The local key is cleared only after the server
/// has accepted them, so a failure leaves them for the next start. `false` if
/// the server has no `report.variant.import`.
final paramVariantsMigrationProvider = FutureProvider<bool>((ref) async {
  final prefs = ref.read(reportPrefsProvider);
  final items = [
    for (final e in prefs.variants.entries)
      for (final v in e.value)
        LocalVariant(
          report: e.key,
          name: v.name,
          params: v.params,
          withInterval: v.withInterval,
        ),
  ];
  if (items.isEmpty) return true;
  try {
    for (var i = 0; i < items.length; i += 200) {
      final end = i + 200 < items.length ? i + 200 : items.length;
      await ref.read(variantsApiProvider).import(items.sublist(i, end));
    }
  } on RpcException catch (e) {
    if (e.code == RpcErrorCode.methodNotFound) return false;
    rethrow;
  }
  ref.read(reportPrefsProvider.notifier).clearVariants();
  return true;
});

/// The parameter variants of report `code`.
final paramVariantsProvider = FutureProvider.autoDispose
    .family<ParamVariants, String>((ref, code) async {
      final local = ref.watch(
        reportPrefsProvider.select((p) => p.variantsOf(code)),
      );
      ParamVariants fromLocal() => ParamVariants(
        server: false,
        items: [
          for (final v in local)
            ParamVariant(
              name: v.name,
              withInterval: v.withInterval,
              params: v.params,
            ),
        ],
      );
      try {
        await ref.watch(paramVariantsMigrationProvider.future);
      } on Object {
        // The local variants stay, and the list still comes from the database.
      }
      try {
        final list = await ref
            .watch(variantsApiProvider)
            .list(report: code, kind: ReportVariantKind.params);
        return ParamVariants(
          server: true,
          items: [
            for (final v in list)
              if (!v.deletionMark)
                ParamVariant(
                  name: v.name,
                  id: v.id,
                  version: v.version,
                  isDefault: v.isDefault,
                ),
            // Variants the migration could not move yet stay usable.
            for (final v in local)
              if (!list.any(
                (s) =>
                    s.name.trim().toLowerCase() == v.name.trim().toLowerCase(),
              ))
                ParamVariant(
                  name: v.name,
                  withInterval: v.withInterval,
                  params: v.params,
                ),
          ],
        );
      } on RpcException catch (e) {
        if (e.code == RpcErrorCode.methodNotFound) return fromLocal();
        rethrow;
      }
    });

/// Writes, reads and removes variants of parameters wherever they live.
class ParamVariantsActions {
  ParamVariantsActions(this.ref, this.code);

  final WidgetRef ref;
  final String code;

  VariantsApi get _api => ref.read(variantsApiProvider);

  void _refresh() => ref.invalidate(paramVariantsProvider(code));

  /// The parameters of [v] and whether it fixes the interval.
  Future<ReportVariant> load(ParamVariant v) async {
    final id = v.id;
    if (id == null) {
      return ReportVariant(
        name: v.name,
        params: v.params ?? const {},
        withInterval: v.withInterval,
      );
    }
    final full = await _api.get(id);
    final spec = JsonReader(full.spec);
    return ReportVariant(
      name: v.name,
      params: deepCopyMap(spec.mapOr('params')),
      withInterval: spec.boolOr('withInterval', false),
    );
  }

  /// Saves [variant]; a variant with the same name is replaced.
  Future<void> save(ParamVariants current, ReportVariant variant) async {
    if (!current.server) {
      ref.read(reportPrefsProvider.notifier).saveVariant(code, variant);
      return;
    }
    final key = variant.name.trim().toLowerCase();
    final same = current.items
        .where((v) => v.onServer && v.name.trim().toLowerCase() == key)
        .firstOrNull;
    await _api.save(
      VariantDraft(
        id: same?.id,
        version: same?.version,
        kind: ReportVariantKind.params,
        report: code,
        name: variant.name,
        spec: {'params': variant.params, 'withInterval': variant.withInterval},
      ),
    );
    _refresh();
  }

  Future<void> delete(ParamVariant v) async {
    final id = v.id;
    if (id == null) {
      ref.read(reportPrefsProvider.notifier).deleteVariant(code, v.name);
      return;
    }
    await _api.markDeleted(id, mark: true, version: v.version);
    _refresh();
  }

  /// «Використовувати за замовчуванням» (personal); [v] `null` resets.
  Future<void> setDefault(ParamVariant? v) async {
    await _api.setDefault(code, v?.id);
    _refresh();
  }

  Future<List<VariantVersion>> history(ParamVariant v) => _api.history(v.id!);

  /// «Відновити»: the spec of [version] becomes a new version.
  Future<void> restore(ParamVariant v, VariantVersion version) async {
    final full = await _api.get(v.id!);
    await _api.save(
      VariantDraft(
        id: v.id,
        version: full.info.version,
        kind: ReportVariantKind.params,
        report: code,
        name: full.info.name,
        description: full.info.description,
        folder: full.info.folder,
        spec: version.spec,
      ),
    );
    _refresh();
  }
}
