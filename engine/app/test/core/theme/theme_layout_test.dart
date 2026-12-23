// The layout is the same in every theme: a theme changes colors, radii, shadows
// and painted lines, never a size, a padding or a border that takes room. Six
// key screens (a journal, a document form with its table and entries, a report,
// a card of the cascade over a form, the interface settings and the shell with
// its menu) are laid out at 1280×700 and 1920×1080 in each theme, and the
// rectangle of every widget with a key or a semantics identifier must be that
// of «chek chek» to the pixel. Unlike golden images, this does not depend on
// the platform's fonts.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../harness_core/harness.dart';
import '../ui/ds/gallery_harness.dart';
import 'theme_screens.dart';

const _windows = [Size(1280, 700), Size(1920, 1080)];

/// The rectangles of [screen] in [window] drawn in [theme].
Future<Map<String, Rect>> _layoutOf(
  WidgetTester tester,
  ThemeScreen screen,
  Size window,
  ThemeData theme,
) async {
  final app = await screen.open(tester, window, [
    appThemeProvider.overrideWithValue(theme),
  ]);
  return app.screen.layout;
}

/// Differences between the layouts [a] and [b]: a widget in only one of them,
/// or one with a different position or size.
List<String> _differences(Map<String, Rect> a, Map<String, Rect> b) => [
  for (final k in a.keys)
    if (!b.containsKey(k))
      'лише в «chek chek»: $k'
    else if (!_same(a[k]!, b[k]!))
      '$k: ${a[k]} → ${b[k]}',
  for (final k in b.keys)
    if (!a.containsKey(k)) 'лише в темі: $k',
];

bool _same(Rect a, Rect b) =>
    (a.left - b.left).abs() < 0.01 &&
    (a.top - b.top).abs() < 0.01 &&
    (a.width - b.width).abs() < 0.01 &&
    (a.height - b.height).abs() < 0.01;

/// «chek chek» with every token of form that takes no room, and many colors,
/// changed: another radius, shadow, heading weight, stripes, bar and palette.
/// It must lay out like «chek chek». (A status shown as a label instead of a
/// pill, `DsShape.statusPills`, does take room: see «the test itself».)
ThemeData _everyTokenChanged() {
  final m = DsThemes.chekchek;
  return AppTheme.build(
    DsThemeSpec(
      code: 'probe',
      label: 'Проба',
      description: '',
      scheme: m.scheme.copyWith(
        primary: const Color(0xFF8A3A14),
        surface: const Color(0xFFFDFDF8),
        outline: const Color(0xFF7D8B7B),
      ),
      tones: m.tones.copyWith(success: const Color(0xFF2F6B2A)),
      colors: m.colors.copyWith(
        page: const Color(0xFFEEF2EA),
        navBackground: const Color(0xFF14243D),
        navSelectedBackground: const Color(0xFF25406A),
        navSelectedBar: const Color(0xFFD9A441),
        focusRing: const Color(0xFF8A3A14),
      ),
      shape: m.shape.copyWith(
        radiusControl: 0,
        radiusCard: 12,
        radiusDialog: 2,
        radiusNavItem: 0,
        elevationMenu: 0,
        elevationCard: 0,
        elevationDialog: 0,
        flatOverlays: true,
        gridStripes: false,
        gridColumnRules: true,
        gridRowRules: true,
        gridFooterRule: GridFooterRule.doubled,
        gridSelectionBar: false,
        headingWeight: DsFontWeight.regular,
      ),
    ),
  );
}

void main() {
  for (final screen in themeScreens) {
    for (final window in _windows) {
      final size = '${window.width.toInt()}×${window.height.toInt()}';
      testWidgets('${screen.name}, $size: the same in every theme', (
        tester,
      ) async {
        final base = await _layoutOf(
          tester,
          screen,
          window,
          AppTheme.of(AppThemeVariant.chekchek),
        );
        expect(base.length, greaterThan(20));
        for (final v in AppThemeVariant.values) {
          if (v == AppThemeVariant.chekchek) continue;
          final other = await _layoutOf(tester, screen, window, AppTheme.of(v));
          final diff = _differences(base, other);
          expect(diff, isEmpty, reason: '«${v.label}», ${screen.name}, $size');
        }
        // Changes every token a theme may change, all together.
        final probe = await _layoutOf(
          tester,
          screen,
          window,
          _everyTokenChanged(),
        );
        expect(
          _differences(base, probe),
          isEmpty,
          reason: 'токени форми й кольори, ${screen.name}, $size',
        );
      });
    }
  }

  group('the test itself', () {
    testWidgets('a padding changed by a theme moves the screen', (
      tester,
    ) async {
      // A theme that pads its fields more (what a theme must not do):
      // the form of a document is laid out otherwise.
      final screen = themeScreens[1];
      const window = Size(1280, 700);
      final base = AppTheme.of(AppThemeVariant.chekchek);
      final before = await _layoutOf(tester, screen, window, base);
      final padded = base.copyWith(
        inputDecorationTheme: base.inputDecorationTheme.copyWith(
          contentPadding: const EdgeInsets.symmetric(
            horizontal: DsSpace.lg,
            vertical: DsSpace.md,
          ),
        ),
      );
      final after = await _layoutOf(tester, screen, window, padded);
      expect(_differences(before, after), isNotEmpty);
    });

    testWidgets('a border that takes room, wider in a theme, moves what is '
        'inside it', (tester) async {
      // A rounded box drawn by a BoxDecoration with a border (the way a
      // theme must not change a radius): a wider border shifts its content.
      Future<Map<String, Rect>> box(double width) async {
        final screen = await pumpComponent(
          tester,
          Container(
            key: const Key('box'),
            decoration: BoxDecoration(
              border: Border.all(width: width),
              borderRadius: BorderRadius.circular(DsRadius.bar),
            ),
            child: const SizedBox(key: Key('inside'), width: 40, height: 20),
          ),
        );
        return screen.layout;
      }

      final thin = await box(1);
      final thick = await box(3);
      expect(thin.keys, containsAll(["[<'box'>]", "[<'inside'>]"]));
      expect(_differences(thin, thick), isNotEmpty);
    });

    testWidgets('a status as a label instead of a pill moves the title bar, '
        'so every theme keeps the pill', (tester) async {
      final screen = themeScreens[1];
      const window = Size(1280, 700);
      final base = AppTheme.of(AppThemeVariant.chekchek);
      final before = await _layoutOf(tester, screen, window, base);
      final labels = base.copyWith(
        extensions: [
          for (final e in base.extensions.values)
            if (e is! DsShape) e,
          DsShape.chekchek.copyWith(statusPills: false),
        ],
      );
      final after = await _layoutOf(tester, screen, window, labels);
      expect(_differences(before, after), isNotEmpty);
      for (final v in AppThemeVariant.values) {
        expect(v.spec.shape.statusPills, isTrue, reason: v.name);
      }
    });

    test('a layout differs from itself in nothing', () {
      const a = {'k': Rect.fromLTWH(0, 0, 10, 10)};
      expect(_differences(a, a), isEmpty);
      expect(_differences(a, const {'k': Rect.fromLTWH(0, 1, 10, 10)}), [
        contains('k:'),
      ]);
      expect(_differences(a, const {}), ['лише в «chek chek»: k']);
    });
  });
}
