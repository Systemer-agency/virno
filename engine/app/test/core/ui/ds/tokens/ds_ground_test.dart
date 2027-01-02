// The grounds of a page: the colour of a section under it, white sheets on it, the
// green of a finished work. What lies on one of them is drawn by the theme of that
// ground, whatever is over it.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../gallery_harness.dart';
import 'ds_ground_harness.dart';

const _sales = DsSectionKind.sales;
const _text = Text('12 300,00');

/// A theme with a colour for each section and one with one white look for all.
final _coloured = AppTheme.of(AppThemeVariant.virno);
final _white = AppTheme.of(AppThemeVariant.values.firstWhere(_hasOneLook));

bool _hasOneLook(AppThemeVariant v) {
  final theme = AppTheme.of(v);
  final looks = theme.extension<DsSections>()!;
  return looks.of(_sales).band == looks.of(DsSectionKind.bank).band;
}

void main() {
  final looks = _coloured.extension<DsSections>()!;

  testWidgets(
    'a page has the colour of its section; a white sheet on it has the '
    'theme of white again, and the section is the same for both',
    (tester) async {
      final screen = await pumpComponent(
        tester,
        const DsPageGround(
          section: _sales,
          child: Column(
            children: [
              _text,
              DsSheetGround(child: _text),
            ],
          ),
        ),
        theme: _coloured,
      );
      final page = screen.first(DsPageGroundHarness.kind);
      final sheet = screen.first(DsSheetGroundHarness.kind);
      expect(page.page, looks.of(_sales).band);
      expect(page.fieldFill, _coloured.colorScheme.surface);
      expect(page.scheme.onSurfaceVariant, looks.of(_sales).muted);
      expect(sheet.page, _coloured.scaffoldBackgroundColor);
      expect(sheet.fieldFill, _coloured.inputDecorationTheme.fillColor);
      expect(
        sheet.scheme.onSurfaceVariant,
        _coloured.colorScheme.onSurfaceVariant,
      );
      expect(page.section, _sales);
      expect(sheet.section, _sales);
    },
  );

  // `Theme.of` gives a copy of the scheme, and the tones are found by a scheme: a
  // page of «Темна» had the dark warning of «virno», which nobody could read.
  testWidgets('the tones of meaning on a page and on its sheets are those of '
      'its own theme', (tester) async {
    for (final variant in AppThemeVariant.values) {
      final theme = AppTheme.of(variant);
      final screen = await pumpComponent(
        tester,
        const DsPageGround(
          section: _sales,
          child: Column(
            children: [
              _text,
              DsSheetGround(child: _text),
            ],
          ),
        ),
        theme: theme,
      );
      final look = theme.extension<DsSections>()!.of(_sales);
      final tones = theme.extension<DsTones>()!;
      final page = screen.first(DsPageGroundHarness.kind).scheme;
      final sheet = screen.first(DsSheetGroundHarness.kind).scheme;
      expect(
        (
          page.toneColor(StatusTone.success),
          page.toneColor(StatusTone.warning),
        ),
        (look.success, look.warning),
        reason: '$variant',
      );
      expect(
        (
          sheet.toneColor(StatusTone.success),
          sheet.toneColor(StatusTone.warning),
        ),
        (tones.success, tones.warning),
        reason: '$variant',
      );
    }
  });

  testWidgets('a page in a page has its own colour, not one over the other', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const DsPageGround(
        section: _sales,
        child: DsPageGround(section: DsSectionKind.bank, child: _text),
      ),
      theme: _coloured,
    );
    final inner = screen.all(DsPageGroundHarness.kind).last;
    expect(inner.page, looks.of(DsSectionKind.bank).band);
    expect(inner.section, DsSectionKind.bank);
  });

  testWidgets('a sheet outside a section changes nothing', (tester) async {
    final screen = await pumpComponent(
      tester,
      const DsSheetGround(child: _text),
      theme: _coloured,
    );
    final sheet = screen.first(DsSheetGroundHarness.kind);
    expect(sheet.page, _coloured.scaffoldBackgroundColor);
    expect(sheet.section, DsSectionKind.desk);
  });

  testWidgets(
    'the check mark is green on every page and on its sheets, and white '
    'on the green page of «Закриття»',
    (tester) async {
      final own = _coloured.extension<DsColors>()!;
      for (final kind in DsSectionKind.values) {
        final screen = await pumpComponent(
          tester,
          DsPageGround(
            section: kind,
            child: const Column(
              children: [
                _text,
                DsSheetGround(child: _text),
              ],
            ),
          ),
          theme: _coloured,
        );
        expect(
          screen.first(DsPageGroundHarness.kind).colors.check,
          kind == DsSectionKind.closing
              ? _coloured.colorScheme.surface
              : own.check,
          reason: '$kind',
        );
        expect(screen.first(DsSheetGroundHarness.kind).colors.check, own.check);
      }
    },
  );

  testWidgets('what follows the section on a white sheet has its colour; in a '
      'theme with one look for all, that of a chosen row', (tester) async {
    for (final (theme, mark) in [
      (_coloured, looks.of(_sales).band),
      (_white, _white.colorScheme.primaryContainer),
    ]) {
      final screen = await pumpComponent(
        tester,
        const DsSectionScope(section: _sales, child: _text),
        theme: theme,
      );
      final scope = screen.first(DsSectionScopeHarness.kind);
      expect(scope.mark, mark);
      expect(scope.tint, isNot(theme.colorScheme.surface));
    }
  });

  testWidgets('a card of a page is white and its fields are those of white', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const DsPageGround(
        section: _sales,
        child: DsCard(child: _text),
      ),
      theme: _coloured,
    );
    final card = screen.first(DsCardHarness.kind);
    expect(card.fill, _coloured.colorScheme.surface);
    expect(card.fieldFill, _coloured.inputDecorationTheme.fillColor);
  });

  testWidgets(
    'a card in the colour of a section, on any page; a white one in a '
    'theme with one look for all',
    (tester) async {
      for (final (theme, fill) in [
        (_coloured, looks.of(DsSectionKind.bank).band),
        (_white, _white.colorScheme.surface),
      ]) {
        final screen = await pumpComponent(
          tester,
          const DsPageGround(
            section: _sales,
            child: DsBandCard(section: DsSectionKind.bank, child: _text),
          ),
          theme: theme,
        );
        expect(screen.first(DsBandCardHarness.kind).fill, fill);
      }
    },
  );

  testWidgets('a finished work is ink and a white check mark on green', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const DsDoneGround(child: _text),
      theme: _coloured,
    );
    final done = screen.first(DsDoneGroundHarness.kind);
    final own = _coloured.extension<DsColors>()!;
    expect(done.scheme.onSurface, own.onBrandGround);
    expect(done.scheme.onSurfaceVariant, own.onBrandGround);
    expect(done.colors.check, own.brandGroundCheck);
    expect(done.colors.focusRing, own.onBrandGround);
  });

  test('what a part of a page chooses holds on its white cards too, and the '
      'same choice gives the same theme', () {
    const rows = _Rows(28);
    final page = AppTheme.ground(_coloured, _sales);
    final chosen = DsGround.themeWith(page, rows);
    expect(chosen.extension<_Rows>(), rows);
    expect(chosen.extension<DsGround>()!.sheet.extension<_Rows>(), rows);
    expect(chosen.extension<DsGround>()!.section, looks.of(_sales));
    expect(chosen.scaffoldBackgroundColor, page.scaffoldBackgroundColor);
    expect(DsGround.themeWith(page, rows), same(chosen));
    expect(
      DsGround.themeWith(page, const _Rows(32)).extension<_Rows>()!.height,
      32,
    );
    // Outside a section there is no sheet to keep.
    final plain = DsGround.themeWith(_coloured, rows);
    expect(plain.extension<_Rows>(), rows);
    expect(plain.extension<DsGround>(), isNull);
  });
}

/// A choice of a part of a page.
@immutable
class _Rows extends ThemeExtension<_Rows> {
  const _Rows(this.height);

  final double height;

  @override
  _Rows copyWith() => this;

  @override
  _Rows lerp(_Rows? other, double t) => this;
}
