import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/session.dart';
import '../../shell/place_actions/place_slots.dart';
import '../../shell/screen_context.dart';

/// The most characters of an unsaved form the helper is told: a document of
/// a few hundred rows is read by its parts, not sent with every question.
const _formLimit = 9000;

/// How long an error on the screen is what the person may be asking about.
const _errorAge = Duration(minutes: 10);

/// What the helper is told of the screen with a question (`context` of
/// `helper.reply`, a JSON object).
///
/// Without the consent to read the base ([data]) it is what the program itself
/// knows and nothing of the base: which page and which type of object is open,
/// which method was refused. With it, also the names, the ids, the parameters
/// of a report and the unsaved form.
final helperScreenProvider = Provider<JsonMap Function({required bool data})>(
  (ref) => ({required data}) {
    final screen = ref.read(screenContextProvider).read();
    final org = ref.read(activeOrganizationProvider).value;
    final object = screen.object;
    final error = freshError(screen);
    return {
      'data': data,
      'today': ref.read(businessTodayProvider),
      'workingPeriod': ref.read(workingPeriodProvider).toString(),
      'page': data ? '${screen.location}' : _pageOnly(screen.location),
      if (data && org != null) 'organization': {'id': org.id, 'name': org.name},
      if (object != null)
        'open': {
          'kind': object.kind.name,
          'type': object.type,
          if (object.kind == ScreenObjectKind.document) 'posted': object.posted,
          if (object.unsaved) 'unsaved': true,
          if (data) ...{
            'id': ?object.id,
            'title': ?object.title,
            'params': ?object.params,
            if (object.unsaved) 'form': ?_shortEnough(object.body),
          },
        },
      if (error != null)
        'lastError': {
          'method': error.method,
          'code': ?error.code,
          if (data) ...{
            'message': error.message,
            if (error.fields.isNotEmpty)
              'fields': [
                for (final f in error.fields.take(20))
                  {'field': ?f.fieldPath, 'message': f.message},
              ],
          },
        },
    };
  },
);

/// The last refusal of the server, if it is recent enough to be on the screen.
ScreenCallError? freshError(ScreenContext screen) {
  final error = screen.lastError;
  if (error == null || error.message.trim().isEmpty) return null;
  return DateTime.now().difference(error.at) < _errorAge ? error : null;
}

/// The address without what names an object of the base: its parameters and its
/// parts that are ids or numbers.
String _pageOnly(Uri location) =>
    [for (final s in location.pathSegments) RegExp(r'\d').hasMatch(s) ? '…' : s]
        .map((s) => '/$s')
        .join();

JsonMap? _shortEnough(JsonMap? body) =>
    body == null || jsonEncode(body).length > _formLimit ? null : body;

/// A question offered to the person: its short [label] and what is asked.
typedef HelperSuggestion = ({String label, String question});

/// What a person is likely to ask on [screen]: at most four. [data] offers the
/// questions that need the figures of the base.
List<HelperSuggestion> helperSuggestions(
  ScreenContext screen, {
  required bool data,
}) {
  HelperSuggestion plain(String text) => (label: text, question: text);
  final error = freshError(screen);
  final object = screen.object;
  return [
    if (error != null) explainError(error.message),
    ...switch (object?.kind) {
      ScreenObjectKind.document => [
        plain('Як заповнити цей документ?'),
        if (object!.posted) ...[
          plain('Які проводки робить цей документ?'),
          plain('Як виправити проведений документ?'),
        ] else ...[
          if (data) plain('Чи можна провести цей документ?'),
          plain('Що станеться, коли його провести?'),
        ],
      ],
      ScreenObjectKind.catalogItem => [
        plain('Як заповнити цю картку?'),
        plain('Де ці дані потім потрібні?'),
      ],
      ScreenObjectKind.report => [
        plain('Як читати цей звіт?'),
        if (data) plain('Що в цьому звіті варте уваги?'),
        plain('Як змінити його параметри?'),
      ],
      null => [
        plain('Що можна зробити на цьому екрані?'),
        if (data) ...[
          plain('Хто нам винен?'),
          plain('Скільки грошей на рахунках?'),
          plain('Які податки сплатити цього місяця?'),
        ] else ...[
          plain('З чого почати роботу в програмі?'),
          plain('Як закрити місяць?'),
        ],
      ],
    },
  ].take(4).toList();
}

/// The question about a refusal: the person sees its whole text, because it
/// goes to the model.
HelperSuggestion explainError(String message) => (
  label: 'Пояснити помилку',
  question:
      'Програма відповіла: «${message.trim()}». Чому так і що мені зробити?',
);

/// The question of «Пояснити помилку» beside a refusal on a form: its message
/// and the messages of its fields that say more than it does.
String explainRefusal(RefusalPlace place) {
  final fields = {
    for (final f in place.fields)
      if (f.message.trim().isNotEmpty && !place.message.contains(f.message))
        f.message.trim(),
  }.take(10);
  return explainError([place.message.trim(), ...fields].join('\n')).question;
}
