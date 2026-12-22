/// How the host is: `engine/crates/proto/src/report.rs`.
library;

class Report {
  const Report(this.text, {this.wrong = const []});
  Report.decode(Map<String, Object?> j)
    : text = j['text']! as String,
      wrong = [for (final w in j['wrong'] as List<Object?>? ?? const []) w! as String];

  /// What is wrong, each with what to do about it. None: all is well.
  final List<String> wrong;

  /// All of it, as it may be given to somebody.
  final String text;
}
