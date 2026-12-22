/// Earlier conversations of the person's own programs, as the host found them in the programs' own
/// files and brought them in (decision 0026).
library;

/// Where the beginning of a session is from. Everything up to the event [until] was said elsewhere:
/// it is no usage, no request and no approval (SI-17).
class BroughtIn {
  const BroughtIn(
    this.agent,
    this.program,
    this.id, {
    required this.at,
    required this.until,
    this.left = const LeftOut(),
  });
  BroughtIn.decode(Map<String, Object?> j)
    : agent = j['agent']! as String,
      program = j['program']! as String,
      id = j['id']! as String,
      at = j['at']! as int,
      until = j['until']! as int,
      left = LeftOut.decode(j['left'] as Map<String, Object?>? ?? const {});

  /// The harness it was held in, and what that calls it.
  final String agent, program, id;
  final int at, until;
  final LeftOut left;
}

/// What of a conversation is not here, beside what is never brought in.
class LeftOut {
  const LeftOut({
    this.messages = 0,
    this.lines = 0,
    this.secrets = 0,
    this.beginning = false,
    this.end = false,
  });
  LeftOut.decode(Map<String, Object?> j)
    : messages = j['messages'] as int? ?? 0,
      lines = j['lines'] as int? ?? 0,
      secrets = j['secrets'] as int? ?? 0,
      beginning = j['beginning'] as bool? ?? false,
      end = j['end'] as bool? ?? false;
  final int messages, lines, secrets;
  final bool beginning, end;

  /// In sentences, each with a space before it; empty if nothing is missing.
  String get words => [
    if (beginning) 'It went on from another conversation, which is not here.',
    if (end) 'Its file was too long to be read to its end.',
    if (lines > 0)
      lines == 1 ? '1 part was too long to be read.' : '$lines parts were too long to be read.',
    if (secrets > 0)
      secrets == 1
          ? '1 thing that looked like a key was taken out.'
          : '$secrets things that looked like keys were taken out.',
  ].map((s) => ' $s').join();
}

/// What a program has of a folder, the last first.
class Looked {
  const Looked(this.conversations, {this.whole = true, this.packed = 0});
  Looked.decode(Map<String, Object?> j)
    : conversations = [
        for (final c in j['conversations']! as List<Object?>)
          Conversation.decode(c! as Map<String, Object?>),
      ],
      whole = j['whole']! as bool,
      packed = j['packed'] as int? ?? 0;
  final List<Conversation> conversations;

  /// All of the program's files were looked at.
  final bool whole;

  /// Files the program has compressed, of whatever folder: they are not read.
  final int packed;
}

class Conversation {
  const Conversation(this.id, this.title, {required this.at, required this.bytes, this.session});
  Conversation.decode(Map<String, Object?> j)
    : id = j['id']! as String,
      title = j['title']! as String,
      at = j['at']! as int,
      bytes = j['bytes']! as int,
      session = j['session'] as String?;

  /// [title] is empty where none was found.
  final String id, title;
  final int at, bytes;

  /// It is here already, as this session.
  final String? session;
}

/// What came of bringing one in: the [session] it is, or [why] it is not here.
class Brought {
  const Brought(this.id, {this.session, this.before = false, this.why});
  Brought.decode(Map<String, Object?> j)
    : id = j['id']! as String,
      session = j['session'] as String?,
      before = j['before'] as bool? ?? false,
      why = j['why'] as String?;
  final String id;
  final String? session, why;
  final bool before;
}

enum OriginalState { same, changed, gone, unknown }

/// The program's own file of one that was brought in and not yet gone on with here.
class Original {
  const Original(this.agent, this.program, this.state);
  Original.decode(Map<String, Object?> j)
    : agent = j['agent']! as String,
      program = j['program']! as String,
      state = OriginalState.values.asNameMap()[j['state']] ?? OriginalState.unknown;
  final String agent, program;
  final OriginalState state;
}
