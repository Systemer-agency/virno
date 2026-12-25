import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/statement_file.dart';

/// The copies of the databases outside the server, for the program
/// administrator (`infobase.listAll` → `offsite`). A server that knows of none
/// (a desktop, no `OBLIK_OFFSITE_STATUS`) does not send it.
class OffsiteCopies {
  const OffsiteCopies({
    required this.state,
    this.successAt,
    this.error,
    this.everyMinutes,
    this.snapshots,
    this.bytes,
  });

  factory OffsiteCopies.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return OffsiteCopies(
      state: OffsiteState.parse(r.optString('state')) ?? OffsiteState.unknown,
      successAt: r.optString('successAt'),
      error: r.optString('error'),
      everyMinutes: r.optInt('everyMinutes'),
      snapshots: r.optInt('snapshots'),
      bytes: r.optInt('bytes'),
    );
  }

  final OffsiteState state;

  /// When the copies were last sent.
  final String? successAt;
  final String? error;
  final int? everyMinutes;
  final int? snapshots;
  final int? bytes;
}

/// The copies of one database outside the server, for its administrator
/// (`infobase.backup.list` → `offsite`).
class BaseOffsite {
  const BaseOffsite({required this.state, this.successAt, this.file});

  factory BaseOffsite.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BaseOffsite(
      state: OffsiteState.parse(r.optString('state')) ?? OffsiteState.unknown,
      successAt: r.optString('successAt'),
      file: r.optString('file'),
    );
  }

  final OffsiteState state;
  final String? successAt;

  /// The newest copy of the database outside the server.
  final String? file;
}

String _last(String? successAt) => successAt == null
    ? 'Копії ще жодного разу не надіслано.'
    : 'Востаннє надіслано ${Fmt.dateTime(successAt)}.';

/// What «Керування базами» says about the copies outside the server.
Widget offsiteNotice(OffsiteCopies copies) {
  final (tone, text, details) = switch (copies.state) {
    OffsiteState.ok => (
      StatusTone.success,
      'Копії баз поза сервером: надіслано ${Fmt.dateTime(copies.successAt)}',
      [
        [
          if (copies.everyMinutes case final minutes?)
            minutes == 60
                ? 'Надсилаються щогодини'
                : 'Надсилаються що $minutes хв',
          if (copies.snapshots case final count?) 'станів у сховищі: $count',
          if (copies.bytes case final bytes?) fileSizeLabel(bytes),
        ].join(' · '),
      ],
    ),
    OffsiteState.running => (
      StatusTone.info,
      'Копії баз поза сервером: надсилаються зараз',
      [_last(copies.successAt)],
    ),
    OffsiteState.late => (
      StatusTone.warning,
      'Копії баз поза сервером давно не надсилалися',
      [_last(copies.successAt), 'Перевірте на сервері контейнер backup.'],
    ),
    OffsiteState.failed => (
      StatusTone.error,
      'Копії баз поза сервером: помилка',
      [?copies.error, _last(copies.successAt)],
    ),
    OffsiteState.off => (
      StatusTone.warning,
      'Копії баз лежать лише на цьому сервері',
      const [
        'Якщо його диск вийде з ладу, зникнуть і бази, і їхні копії. '
            'Як надсилати копії в сховище, описано в deploy/README.md, '
            '«Резервні копії».',
      ],
    ),
    OffsiteState.unknown => (
      StatusTone.warning,
      'Стан копій поза сервером невідомий',
      const [
        'Програма ще не зробила жодної копії, або контейнер backup не '
            'звітує.',
      ],
    ),
  };
  return NoticeBanner(
    key: const Key('offsite-notice'),
    tone: tone,
    icon: DsIcons.server,
    text: text,
    details: details,
  );
}

/// What «Резервні копії» of a database says about its copies outside the
/// server; `null` where there is nothing its administrator needs to know.
/// [newest] is the newest copy on the server.
Widget? baseOffsiteNotice(BaseOffsite copies, {String? newest}) {
  final file = copies.file;
  final (tone, text, details) = switch (copies.state) {
    // Whether the copies leave the server at all is the matter of the program
    // administrator, who sees it in «Керування базами».
    OffsiteState.off || OffsiteState.unknown => (null, '', const <String>[]),
    OffsiteState.ok || OffsiteState.running when file == null => (
      StatusTone.info,
      'Копії цієї бази поза сервером ще немає',
      const ['Її буде надіслано після першої щоденної копії.'],
    ),
    OffsiteState.ok || OffsiteState.running => (
      StatusTone.success,
      'Копії зберігаються й поза сервером. Остання там: $file',
      [
        if (newest != null && newest != file)
          'Новіші копії буде надіслано при наступному запуску.',
      ],
    ),
    OffsiteState.late || OffsiteState.failed => (
      StatusTone.warning,
      'Копії поза сервером зараз не оновлюються',
      [
        if (file != null) 'Остання там: $file.',
        'Повідомте адміністратора програми.',
      ],
    ),
  };
  if (tone == null) return null;
  return NoticeBanner(
    key: const Key('base-offsite-notice'),
    tone: tone,
    icon: DsIcons.server,
    text: text,
    details: details,
  );
}
