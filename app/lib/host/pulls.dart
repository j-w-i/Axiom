/// A pull request as the host tells of it (`engine/crates/proto/src/pulls.rs`). What is in it was
/// written by others.
library;

import 'proto.dart';

enum PullState { open, merged, closed, unknown }

enum CheckState { failed, running, passed, skipped, unknown }

class PullLook {
  const PullLook(this.on, this.branch, [this.pull]);
  PullLook.decode(Json j)
    : on = j['on']! as String,
      branch = j['branch']! as String,
      pull = switch (j['pull']) {
        final Json p => Pull.decode(p),
        _ => null,
      };

  /// Whose repository: `owner/name`; and the branch there.
  final String on, branch;

  /// Null: there is none.
  final Pull? pull;
}

class Pull {
  const Pull(
    this.number,
    this.url,
    this.title, {
    this.state = PullState.open,
    this.draft = false,
    this.base = 'main',
    this.head = '',
    this.conflicts = false,
    this.checks = const [],
    this.comments = const [],
    this.cut = false,
  });
  Pull.decode(Json j)
    : number = j['number']! as int,
      url = j['url']! as String,
      title = j['title']! as String,
      state = PullState.values.asNameMap()[j['state']] ?? PullState.unknown,
      draft = j['draft'] == true,
      base = j['base']! as String,
      head = j['head']! as String,
      conflicts = j['conflicts'] == true,
      checks = [for (final c in j['checks']! as List<Object?>) PullCheck.decode(c! as Json)],
      comments = [for (final c in j['comments']! as List<Object?>) PullComment.decode(c! as Json)],
      cut = j['cut'] == true;
  final int number;

  /// [head]: the commit the checks are of.
  final String url, title, base, head;
  final PullState state;
  final bool draft, conflicts;

  /// There are more checks or comments than these, or longer ones.
  final bool cut;

  /// What failed first.
  final List<PullCheck> checks;

  /// The last first.
  final List<PullComment> comments;
}

class PullCheck {
  const PullCheck(this.name, this.state, [this.url]);
  PullCheck.decode(Json j)
    : name = j['name']! as String,
      state = CheckState.values.asNameMap()[j['state']] ?? CheckState.unknown,
      url = j['url'] as String?;
  final String name;
  final CheckState state;
  final String? url;
}

class PullComment {
  const PullComment(this.id, this.author, this.body, {this.at = '', this.path, this.line});
  PullComment.decode(Json j)
    : id = j['id']! as String,
      author = j['author']! as String,
      at = j['at']! as String,
      path = j['path'] as String?,
      line = j['line'] as int?,
      body = j['body']! as String;
  final String id, author, at, body;

  /// The file and line it is about, if it is about one.
  final String? path;
  final int? line;
}

/// One was opened.
class PullOpened {
  const PullOpened(this.number, this.url);
  PullOpened.decode(Json j) : number = j['number']! as int, url = j['url']! as String;
  final int number;
  final String url;
}
