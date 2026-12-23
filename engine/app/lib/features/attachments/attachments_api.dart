import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/api/ledger_api.dart';
import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/models/server_enums.g.dart';

/// Where a file shown with an object comes from: the contract of a document
/// (`source` of `attachment.list`).
class AttachmentSource {
  const AttachmentSource({
    required this.field,
    required this.fieldLabel,
    required this.type,
    required this.id,
    required this.name,
    required this.label,
  });

  factory AttachmentSource.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AttachmentSource(
      field: r.stringOr('field', ''),
      fieldLabel: r.stringOr('fieldLabel', ''),
      type: r.stringOr('type', ''),
      id: r.requireString('id'),
      name: r.stringOr('name', ''),
      label: r.stringOr('label', ''),
    );
  }

  final String field;
  final String fieldLabel;

  /// The catalog type of the object (`contract`).
  final String type;
  final String id;
  final String name;

  /// «з договору».
  final String label;
}

/// A file attached to a document or a catalog item (`Attachment`).
class Attachment {
  const Attachment({
    required this.id,
    required this.ownerId,
    required this.name,
    required this.mime,
    required this.size,
    this.ownerKind = '',
    this.ownerType = '',
    this.sizeLabel = '',
    this.sha256 = '',
    this.createdAt = '',
    this.createdBy = '',
    this.deletionMark = false,
    this.markedAt,
    this.markedBy,
    this.source,
  });

  factory Attachment.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return Attachment(
      id: r.requireString('id'),
      ownerKind: r.stringOr('ownerKind', ''),
      ownerType: r.stringOr('ownerType', ''),
      ownerId: r.stringOr('ownerId', ''),
      name: r.stringOr('name', ''),
      mime: r.stringOr('mime', 'application/octet-stream'),
      size: r.intOr('size', 0),
      sizeLabel: r.stringOr('sizeLabel', ''),
      sha256: r.stringOr('sha256', ''),
      createdAt: r.stringOr('createdAt', ''),
      createdBy: JsonReader(r.mapOr('createdBy')).stringOr('name', ''),
      deletionMark: r.boolOr('deletionMark', false),
      markedAt: r.optString('markedAt'),
      markedBy: switch (r.optMap('markedBy')) {
        final JsonMap m => JsonReader(m).optString('name'),
        null => null,
      },
      source: switch (r.optMap('source')) {
        final JsonMap m => AttachmentSource.fromJson(m),
        null => null,
      },
    );
  }

  final String id;

  /// `DOCUMENT` or `CATALOG_ITEM`.
  final String ownerKind;
  final String ownerType;
  final String ownerId;
  final String name;
  final String mime;
  final int size;

  /// «1,5 МБ».
  final String sizeLabel;
  final String sha256;

  /// UTC moment of the addition.
  final String createdAt;

  /// Who added the file.
  final String createdBy;
  final bool deletionMark;
  final String? markedAt;
  final String? markedBy;

  /// A file of another object (the contract of a document), which is changed in
  /// that object's own card.
  final AttachmentSource? source;

  /// The program shows it itself: images Flutter decodes.
  bool get isImage => const {
    'image/png',
    'image/jpeg',
    'image/gif',
    'image/webp',
    'image/bmp',
  }.contains(mime);

  bool get isPdf => mime == 'application/pdf';

  /// Viewed in the program, not only saved.
  bool get viewable => isImage || isPdf;
}

/// A file with its bytes (`attachment.get`).
class AttachmentFile {
  const AttachmentFile(this.file, this.bytes);

  final Attachment file;
  final Uint8List bytes;
}

/// What may be attached (`limits` of `attachment.list`).
class AttachmentLimits {
  const AttachmentLimits({
    this.maxBytes = 20 * 1024 * 1024,
    this.maxLabel = '20 МБ',
    this.extensions = const [],
    this.maxFiles = 10,
  });

  factory AttachmentLimits.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AttachmentLimits(
      maxBytes: r.intOr('maxBytes', 20 * 1024 * 1024),
      maxLabel: r.stringOr('maxLabel', ''),
      extensions: r.stringList('extensions'),
      maxFiles: r.intOr('maxFiles', 10),
    );
  }

  final int maxBytes;
  final String maxLabel;

  /// Without the dot: `pdf`, `jpg`.
  final List<String> extensions;
  final int maxFiles;

  /// Whether [name] has an allowed extension.
  bool allows(String name) {
    final dot = name.lastIndexOf('.');
    if (dot < 0) return false;
    return extensions.contains(name.substring(dot + 1).toLowerCase());
  }
}

/// The files of an object (`attachment.list`).
class AttachmentList {
  const AttachmentList({
    required this.ownerLabel,
    required this.items,
    this.limits = const AttachmentLimits(),
    this.addable = true,
    this.addHint,
  });

  factory AttachmentList.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AttachmentList(
      ownerLabel: JsonReader(r.mapOr('owner')).stringOr('label', ''),
      items: [for (final j in r.mapList('items')) Attachment.fromJson(j)],
      limits: AttachmentLimits.fromJson(r.mapOr('limits')),
      addable: r.boolOr('addable', true),
      addHint: r.optString('addHint'),
    );
  }

  final String ownerLabel;
  final List<Attachment> items;
  final AttachmentLimits limits;
  final bool addable;
  final String? addHint;
}

/// A file picked or dropped by the user, before it is sent.
class PickedFile {
  const PickedFile(this.name, this.bytes);

  final String name;
  final Uint8List bytes;
}

/// `attachment.*`.
class AttachmentsApi {
  const AttachmentsApi(this.rpc);

  final Rpc rpc;

  Future<AttachmentList> list(String owner) async => AttachmentList.fromJson(
    asJsonMap(
      // The form of a document makes this request ahead of time.
      await RpcAhead.call(rpc, 'attachment.list', {'owner': owner}),
      'attachment.list',
    ),
  );

  Future<AttachmentFile> get(String id) async {
    final json = asJsonMap(
      await rpc.call('attachment.get', {'id': id}),
      'attachment.get',
    );
    final content = JsonReader(json).stringOr('content', '');
    return AttachmentFile(Attachment.fromJson(json), base64Decode(content));
  }

  /// Sends [files] in one call: the server stores all or none of them.
  Future<List<Attachment>> create(String owner, List<PickedFile> files) async {
    final json = asJsonMap(
      await rpc.call('attachment.create', {
        'owner': owner,
        'files': [
          for (final f in files)
            {'name': f.name, 'content': base64Encode(f.bytes)},
        ],
      }),
      'attachment.create',
    );
    return [
      for (final j in JsonReader(json).mapList('items')) Attachment.fromJson(j),
    ];
  }

  Future<Attachment> markDeleted(String id, {required bool mark}) async =>
      Attachment.fromJson(
        asJsonMap(
          await rpc.call('attachment.markDeleted', {'id': id, 'mark': mark}),
          'attachment.markDeleted',
        ),
      );
}

final attachmentsApiProvider = Provider<AttachmentsApi>(
  (ref) => AttachmentsApi(ref.watch(rpcProvider)),
);

/// The files of [owner], read again when the files of any object change
/// (`changes.since … {entity: attachment}`).
final attachmentListProvider = FutureProvider.autoDispose
    .family<AttachmentList, String>((ref, owner) {
      reloadOnChanges(ref, (c) => c.kind == AuditEntity.attachment);
      return ref.watch(attachmentsApiProvider).list(owner);
    });
