import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';

/// Codes of mod-production used by the client.
abstract final class ProductionCodes {
  static const costSheet = 'production.cost_sheet';
  static const overheadSheet = 'production.overhead_allocation_sheet';
  static const wipStatement = 'production.wip_statement';
  static const outputReport = 'production.output_report';
  static const plannedCostSetting = 'production.planned_cost_setting';
  static const divisionSetup = 'production.division_setup';
  static const division = 'division';
  static const bom = 'production.bom';
}

/// Costing articles (МР 373 п. 305: статті калькулювання).
extension CostArticleLabel on CostArticle {
  String get label => switch (this) {
    CostArticle.materials => 'Сировина й матеріали',
    CostArticle.purchasedSemis => 'Купівельні напівфабрикати та комплектуючі',
    CostArticle.semisOwn => 'Напівфабрикати власного виробництва',
    CostArticle.fuelEnergy => 'Паливо й енергія на технологічні цілі',
    CostArticle.wages => 'Основна заробітна плата',
    CostArticle.social => 'Відрахування на соціальні заходи',
    CostArticle.otherDirect => 'Інші прямі витрати',
    CostArticle.auxServices => 'Послуги допоміжних виробництв',
    CostArticle.overheadVariable => 'Змінні загальновиробничі витрати',
    CostArticle.overheadFixed =>
      'Постійні розподілені загальновиробничі витрати',
    CostArticle.defects => 'Втрати від браку',
  };
}

/// Behaviour of overhead (НП(С)БО 16 п. 16).
extension BehaviorLabel on Behavior {
  String get label => switch (this) {
    Behavior.variable => 'змінні',
    Behavior.fixed => 'постійні',
  };
}

/// Elements of operating costs (НП(С)БО 16 п. 21–26).
extension CostElementLabel on CostElement {
  String get label => switch (this) {
    CostElement.material => 'Матеріальні затрати',
    CostElement.labor => 'Витрати на оплату праці',
    CostElement.social => 'Відрахування на соціальні заходи',
    CostElement.depreciation => 'Амортизація',
    CostElement.other => 'Інші операційні витрати',
  };
}

// Labels of the division settings (mod-production `divisions.rs`).

extension WipMethodLabel on WipMethod {
  String get label => switch (this) {
    WipMethod.none => 'Не оцінювати (усе на випуск)',
    WipMethod.plannedCost => 'За плановою собівартістю',
    WipMethod.directPlanned => 'За прямими статтями планової собівартості',
    WipMethod.materials => 'За вартістю сировини й матеріалів',
    WipMethod.manual => 'Вручну за статтями',
  };
}

extension DirectBaseLabel on DirectBase {
  String get label => switch (this) {
    DirectBase.directMaterials => 'Прямі матеріальні витрати',
    DirectBase.outputQty => 'Кількість випуску',
    DirectBase.plannedCost => 'Планова собівартість випуску',
    DirectBase.manual => 'Ручна база',
  };
}

extension OverheadBaseLabel on OverheadBase {
  String get label => switch (this) {
    OverheadBase.directWages => 'Основна заробітна плата',
    OverheadBase.directCosts => 'Прямі витрати',
    OverheadBase.directMaterials => 'Прямі матеріальні витрати',
    OverheadBase.outputQty => 'Кількість випуску',
    OverheadBase.plannedCost => 'Планова собівартість випуску',
    OverheadBase.manual => 'Ручна база',
  };
}

extension CapacityMeasureLabel on CapacityMeasure {
  String get label => switch (this) {
    CapacityMeasure.outputQty => 'Кількість випуску',
    CapacityMeasure.directWages => 'Основна заробітна плата, грн',
    CapacityMeasure.manual => 'Ручна величина',
  };
}

extension DivisionKindLabel on DivisionKind {
  String get label => switch (this) {
    DivisionKind.main => 'Основне',
    DivisionKind.auxiliary => 'Допоміжне',
  };
}

extension OutputKindLabel on OutputKind {
  String get label => switch (this) {
    OutputKind.products => 'Продукція',
    OutputKind.services => 'Роботи, послуги',
  };
}

/// An expense item with its production attributes (`production.costArticle.list`).
class CostArticleRow {
  const CostArticleRow({
    required this.expenseItem,
    required this.code,
    required this.name,
    required this.account,
    required this.costArticle,
    required this.overheadBehavior,
    required this.element,
    required this.typical,
  });

  factory CostArticleRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return CostArticleRow(
      expenseItem: r.requireString('expenseItem'),
      code: r.stringOr('code', ''),
      name: r.stringOr('name', ''),
      account: r.stringOr('account', ''),
      costArticle:
          CostArticle.parse(r.optString('costArticle')) ??
          CostArticle.otherDirect,
      overheadBehavior:
          Behavior.parse(r.optString('overheadBehavior')) ?? Behavior.variable,
      element: CostElement.parse(r.optString('element')) ?? CostElement.other,
      typical: r.boolOr('typical', false),
    );
  }

  final String expenseItem;
  final String code;
  final String name;
  final String account;
  final CostArticle costArticle;
  final Behavior overheadBehavior;
  final CostElement element;

  /// Whether these are the typical attributes of the code (nothing is stored
  /// yet).
  final bool typical;

  CostArticleRow copyWith({
    CostArticle? costArticle,
    Behavior? overheadBehavior,
    CostElement? element,
  }) => CostArticleRow(
    expenseItem: expenseItem,
    code: code,
    name: name,
    account: account,
    costArticle: costArticle ?? this.costArticle,
    overheadBehavior: overheadBehavior ?? this.overheadBehavior,
    element: element ?? this.element,
    typical: typical,
  );

  bool sameAttrs(CostArticleRow o) =>
      costArticle == o.costArticle &&
      overheadBehavior == o.overheadBehavior &&
      element == o.element;

  JsonMap toChange() => {
    'expenseItem': expenseItem,
    'costArticle': costArticle.wire,
    'overheadBehavior': overheadBehavior.wire,
    'element': element.wire,
  };
}

/// Production settings of a division on a date
/// (`production.divisionSettings.get`).
class DivisionSettingsRow {
  const DivisionSettingsRow({
    required this.division,
    required this.name,
    required this.kind,
    required this.closingLevel,
    required this.wipMethod,
    required this.directBase,
    required this.overheadBase,
    required this.capacityMeasure,
    this.normalCapacity,
    this.fixedOverheadNorm,
    required this.outputKind,
    this.source,
  });

  factory DivisionSettingsRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DivisionSettingsRow(
      division: r.optString('division'),
      name: r.stringOr('name', ''),
      kind: DivisionKind.parse(r.optString('kind')) ?? DivisionKind.main,
      closingLevel: r.intOr('closingLevel', 1),
      wipMethod: WipMethod.parse(r.optString('wipMethod')) ?? WipMethod.none,
      directBase: DirectBase.parse(r.optString('directBase')),
      overheadBase: OverheadBase.parse(r.optString('overheadBase')),
      capacityMeasure: CapacityMeasure.parse(r.optString('capacityMeasure')),
      normalCapacity: r.optString('normalCapacity'),
      fixedOverheadNorm: r.optString('fixedOverheadNorm'),
      outputKind:
          OutputKind.parse(r.optString('outputKind')) ?? OutputKind.products,
      source: r.optString('source'),
    );
  }

  /// `null` means entries without a division.
  final String? division;
  final String name;
  final DivisionKind kind;
  final int closingLevel;
  final WipMethod wipMethod;
  final DirectBase? directBase;
  final OverheadBase? overheadBase;
  final CapacityMeasure? capacityMeasure;
  final String? normalCapacity;
  final String? fixedOverheadNorm;
  final OutputKind outputKind;

  /// The document «Налаштування виробничого підрозділу» that set the values;
  /// `null`: defaults.
  final String? source;
}

/// A proposed row of the planned cost (`production.plannedCost.calculate`).
class PlannedProposal {
  const PlannedProposal({
    required this.item,
    required this.article,
    required this.articleName,
    required this.amount,
  });

  factory PlannedProposal.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PlannedProposal(
      item: r.requireString('item'),
      article: r.requireString('article'),
      articleName: r.stringOr(r'article$', ''),
      amount: r.stringOr('amount', '0'),
    );
  }

  final String item;
  final String article;
  final String articleName;

  /// Per one unit of the product, decimal string (4 digits).
  final String amount;
}

class PlannedFromBom {
  const PlannedFromBom({
    required this.item,
    required this.bomName,
    this.rows = const [],
    this.total = '0',
    this.missing = const [],
  });

  factory PlannedFromBom.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PlannedFromBom(
      item: r.requireString('item'),
      bomName: r.stringOr(r'bom$', ''),
      rows: [for (final j in r.mapList('rows')) PlannedProposal.fromJson(j)],
      total: r.stringOr('total', '0'),
      missing: r.stringList('missing'),
    );
  }

  final String item;
  final String bomName;
  final List<PlannedProposal> rows;

  /// «Разом на одиницю»: the sum of [rows] computed by the server (`total`,
  /// with the same function as the costing of the document).
  final String total;

  /// Materials without a known cost on the date.
  final List<String> missing;
}

/// Typed calls of the `production.*` methods.
/// `production.costArticle.set`: «Записати» of the cost articles follows
/// its verdict for the caller (`methodPermit`).
const costArticleSetMethod = 'production.costArticle.set';

class ProductionApi {
  const ProductionApi(this.rpc);

  final Rpc rpc;

  Future<List<CostArticleRow>> articles() async => [
    for (final j in asJsonList(
      await rpc.call('production.costArticle.list', const {}),
      'production.costArticle.list',
    ))
      CostArticleRow.fromJson(asJsonMap(j, 'production.costArticle.list')),
  ];

  /// Writes the attributes of [rows] and returns the expense items whose cards
  /// changed (a command returns only what it wrote); the table is re-read with
  /// [articles].
  Future<List<String>> setArticles(List<CostArticleRow> rows) async => [
    for (final j in asJsonList(
      await rpc.call(costArticleSetMethod, {
        'items': [for (final r in rows) r.toChange()],
      }),
      costArticleSetMethod,
    ))
      j as String,
  ];

  Future<List<DivisionSettingsRow>> divisionSettings(
    String org, {
    String? date,
  }) async => [
    for (final j in asJsonList(
      await rpc.call('production.divisionSettings.get', {
        'org': org,
        'date': ?date,
      }),
      'production.divisionSettings.get',
    ))
      DivisionSettingsRow.fromJson(
        asJsonMap(j, 'production.divisionSettings.get'),
      ),
  ];

  Future<PlannedFromBom> plannedFromBom({
    required String org,
    required String item,
    required String date,
  }) async => PlannedFromBom.fromJson(
    asJsonMap(
      await rpc.call('production.plannedCost.calculate', {
        'org': org,
        'item': item,
        'date': date,
      }),
      'production.plannedCost.calculate',
    ),
  );
}

final productionApiProvider = Provider<ProductionApi>(
  (ref) => ProductionApi(ref.watch(rpcProvider)),
);

final costArticlesProvider = FutureProvider.autoDispose<List<CostArticleRow>>(
  (ref) => ref.watch(productionApiProvider).articles(),
);

final divisionSettingsProvider = FutureProvider.autoDispose
    .family<List<DivisionSettingsRow>, ({String org, String date})>((ref, key) {
      reloadOnChanges(
        ref,
        (c) => c.isDocument || c.isCatalog || c.entity == '*',
      );
      return ref
          .watch(productionApiProvider)
          .divisionSettings(key.org, date: key.date);
    });

/// Products with a specification (`production.bom`) of an organization.
final bomProductsProvider = FutureProvider.autoDispose
    .family<List<({String id, String name})>, String>((ref, org) async {
      reloadOnChanges(ref, (c) => c.isCatalog || c.entity == '*');
      final page = await ref
          .watch(apiProvider)
          .catalogList(type: ProductionCodes.bom, org: org, limit: 500);
      final seen = <String>{};
      return [
        for (final CatalogItem b in page.items)
          if (!b.deletionMark && !b.isGroup)
            if (b.data['product']?.toString() case final id?
                when id.isNotEmpty && seen.add(id))
              (id: id, name: b.data[r'product$']?.toString() ?? b.name),
      ];
    });

/// The planned materials cost of a product from its specification on a
/// date (`production.plannedCost.calculate`).
final plannedFromBomProvider = FutureProvider.autoDispose
    .family<PlannedFromBom, ({String org, String item, String date})>(
      (ref, key) => ref
          .watch(productionApiProvider)
          .plannedFromBom(org: key.org, item: key.item, date: key.date),
    );
