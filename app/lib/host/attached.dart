part of 'proto.dart';

enum AttachedKind { image, text, file, unknown }

/// What a person gave with their words (decision 0038), as the host found it to be.
class Attached {
  const Attached(this.id, this.name, this.kind, this.bytes, {this.width, this.height});
  factory Attached.decode(Json j) => Attached(
    j['attachment']! as String,
    j['name']! as String,
    _enum(AttachedKind.values, j['kind'], AttachedKind.unknown),
    j['bytes']! as int,
    width: j['width'] as int?,
    height: j['height'] as int?,
  );
  final String id, name;
  final AttachedKind kind;
  final int bytes;

  /// Of a picture.
  final int? width, height;

  static List<Attached> all(Object? j) => [
    for (final a in j as List<Object?>? ?? const []) Attached.decode(a! as Json),
  ];

  /// With one message, and bytes of one part that is sent up.
  static const most = 20, part = 256 * 1024;

  static const _note = '(From Axiom: attached by the person';

  /// A person's words without what the host told the agent under them of what came with them.
  static String wordsOf(String text) {
    final at = text.lastIndexOf(_note);
    return at < 0 ? text : text.substring(0, at).trimRight();
  }
}
