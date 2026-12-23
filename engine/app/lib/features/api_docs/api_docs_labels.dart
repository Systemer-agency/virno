import '../../core/format/plural.dart';
import '../../core/models/api_docs.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/ui/ds/ds.dart';

/// The wording «Опис API» uses for the values of the protocol: what a method's
/// effect, kind and speed mean, what a method mark says, and what the kinds of
/// the model are called.

/// What a method does to the database, for a column and a filter.
String effectLabel(ApiEffect? effect, {String wire = ''}) => switch (effect) {
  ApiEffect.none => 'лише читає',
  ApiEffect.preferences => 'записує налаштування',
  ApiEffect.data => 'записує дані',
  ApiEffect.ledger => 'записує проводки',
  ApiEffect.reporting => 'записує звітність',
  ApiEffect.access => 'змінює доступ',
  ApiEffect.admin => 'адміністрування',
  ApiEffect.external => 'дія поза програмою',
  null => wire.isEmpty ? 'невідомо' : wire,
};

/// What the effect means for the caller of the method.
String effectHint(ApiEffect? effect) => switch (effect) {
  ApiEffect.none =>
    'Нічого не зберігає: виконується й з токеном агента «Лише читання».',
  ApiEffect.preferences =>
    'Зберігає налаштування інтерфейсу, чернетку майстра чи присутність.',
  ApiEffect.data =>
    'Змінює довідники, чернетки документів, параметри або облікову політику.',
  ApiEffect.ledger => 'Записує проводки головної книги й рухи регістрів.',
  ApiEffect.reporting =>
    'Змінює подання звітності, стан ПН у ЄРПН, затвердження.',
  ApiEffect.access =>
    'Користувачі, ролі, сеанси, токени агентів: виконує лише людина, '
        'агентам недоступно.',
  ApiEffect.admin =>
    'База або сервер цілком (створити, скопіювати, відновити, очистити, '
        'видалити): виконує лише людина, агентам недоступно.',
  ApiEffect.external =>
    'Дія поза програмою (повідомлення про проблему, файловий менеджер, '
        'зупинка): лише людина.',
  null => 'Ефект, якого ця версія клієнта не знає.',
};

/// The tone of an effect: reading is calm, the books and the administration
/// stand out.
StatusTone effectTone(ApiEffect? effect) => switch (effect) {
  ApiEffect.none => StatusTone.success,
  ApiEffect.preferences || ApiEffect.data => StatusTone.info,
  ApiEffect.ledger || ApiEffect.reporting => StatusTone.warning,
  ApiEffect.access || ApiEffect.admin || ApiEffect.external => StatusTone.error,
  null => StatusTone.neutral,
};

/// What the backend does with a call (`x-kind`), short.
String kindLabel(ApiMethodKind? kind) => switch (kind) {
  ApiMethodKind.query => 'запит',
  ApiMethodKind.command => 'команда',
  ApiMethodKind.job => 'фонова задача',
  ApiMethodKind.admin => 'адміністрування',
  null => 'невідомо',
};

/// What the kind means for the caller of the method.
String kindHint(ApiMethodKind? kind) => switch (kind) {
  ApiMethodKind.query => 'Лише читає, нічого не змінює.',
  ApiMethodKind.command =>
    'Коротка зміна даних: відповідь — квитанція (x-receipt).',
  ApiMethodKind.job =>
    'Довга зміна у фоні: повертає jobId, показує хід, продовжується після '
        'обриву.',
  ApiMethodKind.admin =>
    'Дія над базою або сервером цілком: агентам недоступно.',
  null => 'Вид методу, якого ця версія клієнта не знає.',
};

/// How fast a query is (`x-speed`), short.
String speedLabel(ApiSpeed speed) => switch (speed) {
  ApiSpeed.fast => 'швидко',
  ApiSpeed.slowOnLargeData => 'довго на великих даних',
  ApiSpeed.dependsOnParams => 'швидкість за параметрами',
  ApiSpeed.fastOrComputes => 'зазвичай миттєво',
};

/// What the speed means for the caller of the query; [rule] says when a query
/// of [ApiSpeed.dependsOnParams] is fast (`x-speedRule`).
String speedHint(ApiSpeed speed, {String? rule}) => switch (speed) {
  ApiSpeed.fast => 'Швидко за будь-якого обсягу даних.',
  ApiSpeed.slowOnLargeData => 'Що більше даних (період, уся база), то довше.',
  ApiSpeed.dependsOnParams => switch (rule) {
    final r? when r.isNotEmpty => 'Залежить від параметрів: $r',
    _ => 'Залежить від параметрів.',
  },
  ApiSpeed.fastOrComputes =>
    'Зазвичай миттєво; якщо треба дорахувати — сервер дораховує сам, '
        'відповідь приходить пізніше.',
};

/// The kind of a method and, for a query, its speed: «запит, швидко».
String kindWithSpeed(ApiMethodKind? kind, ApiSpeed? speed) => [
  kindLabel(kind),
  if (kind == ApiMethodKind.query && speed != null) speedLabel(speed),
].join(', ');

/// A mark of a method beyond its effect.
enum ApiMark {
  /// The user (or the agent using the user's token) may not call it: the reason
  /// is in the tooltip and on the page.
  unavailable('вам недоступний', StatusTone.error),
  confirm('за згодою людини', StatusTone.info),
  irreversible('незворотний', StatusTone.warning),
  clientOnly('лише для інтерфейсу', StatusTone.neutral),
  beta('бета', StatusTone.info),
  experimental('експериментальний', StatusTone.info);

  const ApiMark(this.label, this.tone);

  final String label;
  final StatusTone tone;
}

/// The marks of [method].
List<ApiMark> marksOf(ApiMethodBrief method) => [
  if (method.unavailable != null) ApiMark.unavailable,
  if (method.irreversible)
    ApiMark.irreversible
  else if (method.confirm)
    ApiMark.confirm,
  if (method.audience == ApiAudience.client) ApiMark.clientOnly,
  if (method.stability == ApiStability.beta) ApiMark.beta,
  if (method.stability == ApiStability.experimental) ApiMark.experimental,
];

/// «Вам недоступно» with the reason the server gave ([unavailableOf]).
String unavailableText(String reason) =>
    reason.isEmpty ? 'Вам недоступно.' : 'Вам недоступно: $reason';

/// How the caller works with the API: with a user session or with the access of
/// an agent token.
String accessTokenLabel(String? token) => switch (token) {
  null => 'сеанс користувача',
  final wire => switch (TokenAccess.parse(wire)) {
    TokenAccess.read => 'токен агента «Лише читання»',
    TokenAccess.write => 'токен агента «Читання і запис»',
    null => 'токен агента ($wire)',
  },
};

String moduleKindLabel(ApiModuleKind kind) => switch (kind) {
  ApiModuleKind.module => 'Модуль',
  ApiModuleKind.area => 'Область модуля',
  ApiModuleKind.namespace => 'Простір методів',
};

String audienceLabel(ApiAudience? audience) => switch (audience) {
  ApiAudience.public => 'для всіх',
  ApiAudience.client => 'лише для інтерфейсу програми',
  null => 'невідомо',
};

String stabilityLabel(ApiStability? stability) => switch (stability) {
  ApiStability.stable => 'стабільний',
  ApiStability.beta => 'бета: може змінитися',
  ApiStability.experimental => 'експериментальний',
  null => 'невідомо',
};

/// The kinds of the model, as the tabs and the search name them.
String schemaKindLabel(ApiSchemaKind kind) => switch (kind) {
  ApiSchemaKind.doc => 'Тип документа',
  ApiSchemaKind.catalog => 'Довідник',
  ApiSchemaKind.report => 'Звіт',
  ApiSchemaKind.regform => 'Регламентована форма',
  ApiSchemaKind.schema => 'Спільна схема',
  ApiSchemaKind.error => 'Помилка',
  ApiSchemaKind.calcRule => calcRuleLabel,
};

const calcRuleLabel = 'Правило розрахунку';

/// The label of a hit whose kind this version does not know.
const unknownSearchKindLabel = 'Інше';

String searchKindLabel(SearchItemKind? kind) => switch (kind) {
  SearchItemKind.method => 'Метод',
  SearchItemKind.documentType => 'Тип документа',
  SearchItemKind.catalogType => 'Довідник',
  SearchItemKind.report => 'Звіт',
  SearchItemKind.regform => 'Регламентована форма',
  SearchItemKind.guide => 'Рецепт',
  SearchItemKind.calcRule => calcRuleLabel,
  // These are places in the interface: the search of the screen does not ask
  // for them (ApiDocsApi.searchKinds), but a row of one still says what it is.
  SearchItemKind.section => 'Розділ меню',
  SearchItemKind.processor => 'Обробка',
  SearchItemKind.setting => 'Налаштування',
  SearchItemKind.helpPage => 'Сторінка довідки',
  null => unknownSearchKindLabel,
};

/// «18 методів», «1 метод», «3 методи».
String methodsCount(int n) =>
    '$n ${pluralForm(n, 'метод', 'методи', 'методів')}';
