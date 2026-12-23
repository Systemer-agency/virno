import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/models/sections.dart';
import '../sections/sections_provider.dart';

/// The single tax panel processors in the server's menu: `fop.panelScreen` for
/// a ФОП, `fop.singleTaxPanelScreen` for a legal entity on the single tax (a
/// ТОВ is not a ФОП). The server shows each organization the one meant for it.
const singleTaxPanelScreens = {'fop.panelScreen', 'fop.singleTaxPanelScreen'};

/// The single tax panel's label in [sections]: the label of the
/// [singleTaxPanelScreens] processor that the organization uses (the text is
/// the server's; the client does not choose it by the kind of payer); `null` if
/// the menu has neither.
String? singleTaxPanelTitle(List<SectionInfo> sections) {
  for (final s in sections) {
    for (final i in s.items) {
      if (i.kind == MenuItemKind.processor &&
          i.visible &&
          singleTaxPanelScreens.contains(i.code)) {
        return i.label;
      }
    }
  }
  return null;
}

/// [singleTaxPanelTitle] for the active organization's menu
/// ([sectionsProvider]); `null` while the menu is unknown.
final singleTaxPanelTitleProvider = Provider<String?>(
  (ref) => singleTaxPanelTitle(ref.watch(sectionsProvider).value ?? const []),
);
