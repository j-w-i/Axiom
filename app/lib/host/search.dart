import 'proto.dart';

/// Where [words] are in a text: from and to, in the code units of Dart.
typedef Span = (int from, int to);

/// What a search over all sessions found: `engine/crates/proto/src/search.rs`.
class Searched {
  const Searched(this.hits, {this.building = false, this.more = false});
  Searched.decode(Json j)
    : hits = [
        for (final h in j['hits'] as List<Object?>? ?? const []) FoundSession.decode(h! as Json),
      ],
      building = j['building'] as bool? ?? false,
      more = j['more'] as bool? ?? false;

  /// First the sessions that are called so, then a place of each in which it was said.
  final List<FoundSession> hits;

  /// What was said before the host kept an index is still being read.
  final bool building;

  /// There is more than this.
  final bool more;
}

class FoundSession {
  const FoundSession(this.session, this.title, this.at, {this.workspace, this.said});
  FoundSession.decode(Json j)
    : session = j['session']! as String,
      title = j['title']! as String,
      workspace = j['workspace'] as String?,
      at = j['at']! as int,
      said = j['said'] == null ? null : FoundSaid.decode(j['said']! as Json);

  final String session, title;
  final String? workspace;

  /// When it was said, or when the session was last worked in: milliseconds since 1970.
  final int at;
  final FoundSaid? said;
}

/// Something that was said.
class FoundSaid {
  const FoundSaid(this.agent, this.item, this.by, this.snippet, this.marks);
  factory FoundSaid.decode(Json j) {
    final snippet = j['snippet']! as String;
    return FoundSaid(
      j['agent']! as String,
      j['item']! as String,
      j['by']! as String,
      snippet,
      _spans(snippet, [
        for (final m in j['marks']! as List<Object?>)
          if (m case [final int from, final int to]) (from, to),
      ]),
    );
  }
  final String agent, item;

  /// The name of the agent whose words they are; empty: its person's.
  final String by;
  final String snippet;

  /// In order, and none over another.
  final List<Span> marks;

  /// The host counts characters, and Dart the halves of some.
  static List<Span> _spans(String s, List<Span> marks) {
    final at = <int>[0];
    for (final r in s.runes) {
      at.add(at.last + (r > 0xFFFF ? 2 : 1));
    }
    final out = <Span>[];
    var end = 0;
    for (final (from, to) in marks) {
      if (from < 0 || to <= from || to >= at.length || at[from] < end) continue;
      out.add((at[from], end = at[to]));
    }
    return out;
  }
}
