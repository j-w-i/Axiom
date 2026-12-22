/// Why a run began that nobody's word began, and what comes of going on with one that was cut short:
/// `engine/crates/proto/src/told.rs`.
library;

/// Why a run began, where nothing new was said to the agent.
enum Why {
  /// Its program went on by itself.
  itself,

  /// The run before it was cut short by the end of the host, and its person had it go on.
  continued,
  unknown;

  static Why? decode(Object? v) =>
      v == null ? null : values.where((w) => w.name == v).firstOrNull ?? unknown;
}

/// What came of `agent.continue`: the run that began; or none, because its program cannot take up what
/// was said before. Asked again with `anew`, it begins again with what its person said last.
class Continued {
  const Continued(this.run, {this.anew = false});
  Continued.decode(Map<String, Object?> j)
    : run = j['run'] as String?,
      anew = j['anew'] as bool? ?? false;
  final String? run;
  final bool anew;
}
