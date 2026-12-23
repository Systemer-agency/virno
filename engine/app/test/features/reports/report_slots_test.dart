// Checks what the real client modules add to the reports (`reportViewer`), in
// the order the reports show it: the order of `lib/modules.dart` and the parts
// of each addition (none in the open program). A new or moved addition, or a
// change in the order of the modules, shows here first.
// report_list_page/report_list_slot_test.dart and
// report_viewer_page/report_viewer_slot_test.dart check where the parts appear
// on the screens.
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/features/reports/report_slots.dart';
import 'package:oblik/modules.dart';

/// The parts [e] has, in the order of [ReportExtension].
String _parts(ReportExtension e) => [
  if (e.pages.isNotEmpty) 'pages',
  if (e.redirect != null) 'redirect',
  if (e.variantForms) 'variantForms',
  if (e.list != null) 'list',
  if (e.buttons != null) 'buttons',
  if (e.cellOptions != null) 'cellOptions',
  if (e.hiddenParams.isNotEmpty) 'hiddenParams',
].join('+');

GoRoute _page(String path) =>
    GoRoute(path: path, builder: (_, _) => throw UnimplementedError());

void main() {
  test('the additions of the modules to the reports', () {
    expect(reportViewer.name, 'reports.viewer');
    final found = [
      for (final m in clientModules)
        for (final c in m.contributes)
          if (identical(c.slot, reportViewer))
            '${m.code} ${c.code ?? '*'} ${_parts(c.value as ReportExtension)}',
    ];
    // No module of the open program adds to the reports; the report builder of
    // the Enterprise edition does, in its own package.
    expect(found, isEmpty);
  });

  test('merged: the additions for every report first, then those of the '
      'report, each in the order of the modules', () {
    final a = ClientModule(
      'alpha',
      label: 'Альфа',
      contributes: [
        reportViewer.on(
          'r',
          ReportExtension(
            pages: [_page('a-on')],
            redirect: (_) => '/a-on',
            hiddenParams: const {'a-on'},
          ),
        ),
        reportViewer.add(
          ReportExtension(
            pages: [_page('a')],
            redirect: (q) => q['go'] == 'a' ? '/a' : null,
            hiddenParams: const {'a'},
          ),
        ),
      ],
    );
    final b = ClientModule(
      'beta',
      label: 'Бета',
      contributes: [
        reportViewer.add(
          ReportExtension(
            pages: [_page('b')],
            redirect: (_) => '/b',
            variantForms: true,
          ),
        ),
      ],
    );
    final modules = ActiveModules([a, b]);
    final every = reportExtensionsOf(modules);
    expect([for (final p in every.pages.cast<GoRoute>()) p.path], ['a', 'b']);
    expect(every.hiddenParams, {'a'});
    // The first redirect that names a location.
    expect(every.redirect(const {'go': 'a'}), '/a');
    expect(every.redirect(const {}), '/b');
    final r = reportExtensionsOf(modules, 'r');
    expect(
      [for (final p in r.pages.cast<GoRoute>()) p.path],
      ['a', 'b', 'a-on'],
    );
    expect(r.redirect(const {}), '/b');
    expect(r.hiddenParams, {'a', 'a-on'});
    expect(r.variantForms, isTrue);
  });
}
