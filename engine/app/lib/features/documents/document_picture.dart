import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/models/sections.dart';
import '../../core/modules/active_modules.dart';
import '../../core/ui/ds/ds.dart';
import '../sections/sections_provider.dart';
import 'document_slots.dart';

/// The picture of a document by its type: in a row of a journal, on a button that
/// makes one.
typedef DocumentPictures = GlassIconData Function(String type);

/// The picture of every document type: the one its module draws
/// ([documentPicture]), else that of the section the server places the type in
/// («Повернення товарів постачальнику» of «Закупівля»). A type with no section has
/// the picture of «Головне».
final documentPictureProvider = Provider<DocumentPictures>((ref) {
  final modules = ref.watch(activeModulesProvider);
  final sections = ref.watch(sectionsProvider).value ?? const <SectionInfo>[];
  final known = <String, GlassIconData>{};
  return (type) => known[type] ??=
      _engine[type] ??
      modules.of(documentPicture, type).firstOrNull ??
      switch (sectionOfDocumentType(type, sections)) {
        final code? => sectionPicture(
          sections.firstWhere((s) => s.code == code),
        ),
        null => GlassIcons.desk,
      };
});

/// The documents of the engine itself, which no module draws.
final _engine = <String, GlassIconData>{'month_closing': GlassIcons.closing};
