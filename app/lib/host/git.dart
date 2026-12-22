/// Branches as the host tells of them (`engine/crates/proto/src/git.rs`).
library;

import 'proto.dart';

/// A branch of a repository's own, or one of a remote's as of the last fetch.
class Branch {
  const Branch(this.name, {this.remote = false, this.current = false, this.upstream, this.at = 0});
  Branch.decode(Json j)
    : name = j['name']! as String,
      remote = j['remote'] == true,
      current = j['current'] == true,
      upstream = j['upstream'] as String?,
      at = j['at']! as int;
  final String name;

  /// It is a remote's: `origin/main`.
  final bool remote;

  /// It is the one that is out.
  final bool current;

  /// The one it follows, if git knows.
  final String? upstream;

  /// When its last commit was made, in seconds.
  final int at;
}

/// A branch is out, and what there is to say of that.
class Switched {
  const Switched(this.branch, this.said);
  Switched.decode(Json j) : branch = j['branch']! as String, said = j['said']! as String;
  final String branch, said;
}
