import 'proto.dart';

/// What whoever has a session open is told, as a fault, when it was deleted:
/// `engine/crates/proto/src/gone.rs`.
const deletedWords = 'this session was deleted';

/// What came of deleting a session: it is gone, or there is something to be allowed first and nothing
/// was deleted.
class Deleted {
  const Deleted({this.gone = false, this.works = false, this.only = const []});
  Deleted.decode(Json j)
    : gone = j['gone'] as bool? ?? false,
      works = j['works'] as bool? ?? false,
      only = [for (final o in j['only'] as List<Object?>? ?? const []) OnlyIn.decode(o! as Json)];
  final bool gone;

  /// Agents are at work in it.
  final bool works;

  /// Agents whose copy of the folder has something that is nowhere else.
  final List<OnlyIn> only;
}

class OnlyIn {
  const OnlyIn(this.agent, this.name, this.files);
  OnlyIn.decode(Json j)
    : agent = j['agent']! as String,
      name = j['name']! as String,
      files = j['files'] as int?;
  final String agent, name;

  /// Files or folders. Null: that cannot be told.
  final int? files;
}
