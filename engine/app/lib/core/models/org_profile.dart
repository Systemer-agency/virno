import 'catalog.dart';
import 'server_enums.g.dart';

// The kind and the tax system of an organization are generated.
export 'server_enums.g.dart' show OrgKind, OrgTaxSystem, ReportingFramework;

/// The activity profile of an organization: it decides which business sections
/// are shown.
///
/// Reads the `organization` fields (`kind`, `taxSystem`, `vatPayer`,
/// `reportingFramework`, `has*` flags) as the server returns them
/// (`catalog.list` / `catalog.get`). The tax status (`taxSystem`, `vatPayer`)
/// is the one in force today according to the «Податковий статус» documents,
/// computed by the server. The client keeps no dates itself, so a status dated
/// in the future switches the screens on its date (the list of reports, the
/// closing steps, the sections, the dashboard) without reposting. Organizations
/// in older databases have no flags yet; for them the defaults assume a legal
/// entity with stock, employees and fixed assets, and an individual
/// entrepreneur (ФОП) without stock or fixed assets.
class OrgProfile {
  const OrgProfile({
    this.kind = OrgKind.legal,
    this.taxSystem = OrgTaxSystem.general,
    this.vatPayer = false,
    this.reportingFramework,
    this.flags = const {},
  });

  factory OrgProfile.of(CatalogItem? org) {
    if (org == null) return const OrgProfile();
    final d = org.data;
    final legalForm = d['legalForm']?.toString().toLowerCase() ?? '';
    final code = d['edrpou']?.toString().trim() ?? '';
    final kind =
        OrgKind.parse(d['kind']) ??
        // An organization without `kind`: the РНОКПП (10 digits) of
        // the code field or the legal form text tells an individual
        // entrepreneur apart.
        (legalForm == 'fop' ||
                legalForm.contains('фізична особа') ||
                code.length == 10
            ? OrgKind.fop
            : OrgKind.legal);
    final flags = <String, bool>{};
    for (final name in profileFlags) {
      final v = d[name];
      if (v is bool) flags[name] = v;
    }
    return OrgProfile(
      kind: kind,
      taxSystem: OrgTaxSystem.parse(d['taxSystem']) ?? OrgTaxSystem.general,
      vatPayer: d['vatPayer'] == true,
      reportingFramework: ReportingFramework.parse(d['reportingFramework']),
      flags: flags,
    );
  }

  /// The same organization with the tax status as of another date (the
  /// reporting period of a form).
  OrgProfile withStatus({
    required OrgTaxSystem taxSystem,
    required bool vatPayer,
  }) => OrgProfile(
    kind: kind,
    taxSystem: taxSystem,
    vatPayer: vatPayer,
    reportingFramework: reportingFramework,
    flags: flags,
  );

  /// Activity flags of the organization.
  static const profileFlags = [
    'hasInventory',
    'hasProduction',
    'hasRetail',
    'hasEmployees',
    'hasForeignCurrency',
    'hasFixedAssets',
    // «Транспорт і ПММ» and «Комісія і переробка»; a card without the key (in
    // older databases) defaults to yes
    'hasTransport',
    'hasConsignment',
  ];

  /// A legal entity (юридична особа) or a ФОП (фізична особа — підприємець).
  final OrgKind kind;
  final OrgTaxSystem taxSystem;
  final bool vatPayer;

  /// `null` when not set.
  final ReportingFramework? reportingFramework;
  final Map<String, bool> flags;

  bool get isFop => kind == OrgKind.fop;

  /// Value of a profile flag, with the defaults described in the class doc.
  bool flag(String name) =>
      flags[name] ??
      switch (name) {
        'hasInventory' => !isFop,
        'hasEmployees' => true,
        'hasFixedAssets' => !isFop,
        'hasForeignCurrency' => !isFop,
        'hasTransport' || 'hasConsignment' => true,
        _ => false,
      };

  /// Profit tax declaration applies only to the general tax system
  /// (ПКУ розд. III); ФОП never files it.
  bool get paysProfitTax => !isFop && taxSystem == OrgTaxSystem.general;

  /// Payer of the single tax (ПКУ гл. 1 розд. XIV), of any group.
  bool get paysSingleTax => taxSystem.isSingleTax;
}

/// The rules of a system of taxation the client reads in more than one
/// place (the profile of an organization, the draft of the wizard).
extension OrgTaxSystemRules on OrgTaxSystem {
  /// The single tax, of any group (ПКУ гл. 1 розд. XIV).
  bool get isSingleTax => switch (this) {
    OrgTaxSystem.general => false,
    OrgTaxSystem.single1 ||
    OrgTaxSystem.single2 ||
    OrgTaxSystem.single3 => true,
  };
}
