// Tests `DsBlockBorder`, the edge of a block of a page: a line of ink over its
// start, an even line around the rest; it takes no room, and its upper corners
// are square.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

void main() {
  const rect = Rect.fromLTWH(0, 0, 100, 60);

  test('the colours of the scheme, and no room of its own', () {
    for (final v in AppThemeVariant.values) {
      final scheme = v.spec.scheme;
      final border = DsBlockBorder.of(scheme, radius: v.spec.shape.radiusCard);
      expect(border.start, scheme.onSurface);
      expect(border.line, scheme.outlineVariant);
      expect(border.dimensions, EdgeInsets.zero);
      expect(AppTheme.of(v).cardTheme.shape, border);
    }
  });

  test('square at the start, the corners of a sheet at the end', () {
    final path = DsBlockBorder.of(
      DsThemes.virno.scheme,
      radius: 6,
    ).getOuterPath(rect);
    expect(path.contains(const Offset(0.5, 0.5)), isTrue);
    expect(path.contains(const Offset(99.5, 0.5)), isTrue);
    expect(path.contains(const Offset(0.5, 59.5)), isFalse);
    expect(path.contains(const Offset(99.5, 59.5)), isFalse);
  });

  test('the line of ink is drawn over the even line', () {
    final border = DsBlockBorder.of(DsThemes.virno.scheme, radius: 6);
    expect(
      (Canvas canvas) => border.paint(canvas, rect),
      paints
        ..rrect(color: border.line, strokeWidth: DsLine.rule)
        ..rect(
          color: border.start,
          rect: const Rect.fromLTWH(0, 0, 100, DsLine.block),
        ),
    );
  });

  test('two borders are equal when they look alike', () {
    final a = DsBlockBorder.of(DsThemes.virno.scheme, radius: 6);
    expect(a, DsBlockBorder.of(DsThemes.virno.scheme, radius: 6));
    expect(
      a.hashCode,
      DsBlockBorder.of(DsThemes.virno.scheme, radius: 6).hashCode,
    );
    expect(a, isNot(DsBlockBorder.of(DsThemes.virno.scheme, radius: 0)));
    expect(a.scale(0.5), DsBlockBorder.of(DsThemes.virno.scheme, radius: 3));
  });
}
