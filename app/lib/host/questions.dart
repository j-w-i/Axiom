part of 'proto.dart';

/// One of what may be chosen.
class AskOption {
  const AskOption(this.id, this.label, {this.detail = ''});
  AskOption.decode(Json j)
    : id = j['id']! as String,
      label = j['label']! as String,
      detail = j['detail'] as String? ?? '';
  final String id, label, detail;
}

/// One thing an agent wants to know.
class Ask {
  const Ask(
    this.id,
    this.text, {
    this.head = '',
    this.options = const [],
    this.many = false,
    this.own = true,
  });
  Ask.decode(Json j)
    : id = j['id']! as String,
      text = j['text']! as String,
      head = j['head'] as String? ?? '',
      options = [
        for (final o in j['options'] as List<Object?>? ?? const []) AskOption.decode(o! as Json),
      ],
      many = j['many'] as bool? ?? false,
      own = j['own'] as bool? ?? false;
  final String id, text, head;
  final List<AskOption> options;

  /// Several may be chosen.
  final bool many;

  /// It can be answered in own words.
  final bool own;
}

/// What a person answered to one [Ask]: the options by their ids, and their own words.
class Pick {
  const Pick(this.id, {this.options = const [], this.words});
  Pick.decode(Json j)
    : id = j['id']! as String,
      options = [for (final o in j['options'] as List<Object?>? ?? const []) o! as String],
      words = j['words'] as String?;
  final String id;
  final List<String> options;
  final String? words;
  Json encode() => {'id': id, if (options.isNotEmpty) 'options': options, 'words': ?words};
}

enum Put { answered, dismissed, expired, unknown }

/// An agent wants to know something. No [RequestOpened], and nothing is allowed by an answer (SI-2).
class QuestionOpened extends Body {
  const QuestionOpened(this.question, this.agent, this.asks, {this.digest = '', this.run});
  final String question, agent;
  final String? run;
  final List<Ask> asks;

  /// Names exactly these; sent back with the answer.
  final String digest;
}

class QuestionClosed extends Body {
  const QuestionClosed(this.question, this.how, [this.said = const []]);
  final String question;
  final Put how;
  final List<Pick> said;
}

/// What was asked and what was said to it, in words: for the conversation, and to say it again.
String saidOf(List<Ask> asks, List<Pick> said) {
  final out = <String>[];
  for (final a in asks) {
    final p = said.where((p) => p.id == a.id).firstOrNull;
    if (p == null) continue;
    final all = [
      for (final o in a.options)
        if (p.options.contains(o.id)) o.label,
      ?p.words,
    ];
    out.add([a.text, if (all.length == 1) all.single else for (final x in all) '- $x'].join('\n'));
  }
  return out.join('\n\n');
}
