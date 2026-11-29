import '../host/host_store.dart';
import '../host/proto.dart';
import '../patterns/model_name.dart';
import '../transcript/safe_text.dart';
import '../ui/prefs.dart';
import 'start.dart';

/// A model that can be chosen: of which account or program.
class Offer {
  const Offer(this.harness, this.connection, this.provider, this.model);
  final String harness;

  /// Of Axiom's own, the account; of a program, another than its first.
  final String? connection, provider;

  /// Without a name: whatever a program takes by itself.
  final ModelInfo model;
  bool get byDefault => model.id.isEmpty;

  /// What it is kept by, in favourites and the like: an account's, whoever runs it.
  String get key => offerKey(provider != null ? listedAs : harness, connection, model.id);

  String get name => byDefault ? 'Default model' : modelName(model.id, model.name);
}

String offerKey(String harness, String? connection, String model) =>
    '$harness\n${connection ?? ''}\n$model';

/// The harness of a model of an account that nobody chose one for: whichever runs them, as chosen in
/// Settings (decision 0023). The host keeps the agent as the one that does.
const chosenRunner = '';

/// What the models of accounts are kept by, in the host's lists and in a person's favourites: as
/// when Axiom ran them itself.
const listedAs = 'axiom';

/// Who runs the models of accounts for [harness]: the one chosen in Settings for [chosenRunner].
HarnessInfo? runnerOf(HostStore s, String harness) => harness == chosenRunner
    ? s.harnesses.where((h) => h.chosen).firstOrNull
    : s.harnesses.where((h) => h.id == harness && h.runsAccounts).firstOrNull;

/// Whether [harness] runs a model of an account and not a program's own. Axiom's loop did, in
/// sessions of before.
bool runsAccounts(HostStore s, String harness) =>
    harness == chosenRunner || harness == listedAs || runnerOf(s, harness) != null;

/// Why [runner] cannot run the models of [c], if it cannot.
String? cannotRun(Connection c, HarnessInfo? runner) => c.plan
    ? 'A plan runs only in Codex.'
    : runner != null && !runner.runs.contains(c.provider)
    ? '${runner.name} cannot run its models.'
    : null;

/// An account or a program, and the models it has.
class Source {
  const Source(
    this.harness,
    this.connection,
    this.provider,
    this.name,
    this.note,
    this.models,
    this.at, {
    this.why,
  });
  final String harness, name, note;
  final String? connection, provider;
  final List<Offer> models;

  /// Why none of its models can be run, if that is so; it has none then.
  final String? why;

  /// When they were said to be there; 0 if that is from a program's documentation, null if it was just
  /// now or never.
  final int? at;
}

/// What is known of all accounts and programs that are there, or of one [harness] only. Nobody is
/// asked. The models of accounts are offered as [runner]'s, or [harness]'s where that runs them; a
/// harness that runs them is not offered with models of its own.
List<Source> sourcesOf(HostStore s, {String? harness, String runner = chosenRunner}) {
  ModelList? listed(String h, String? c) =>
      s.lists.where((l) => l.harness == h && l.connection == c).firstOrNull;
  Source account(Connection c, String h) {
    final why = cannotRun(c, runnerOf(s, h));
    final all = s.modelsOf(c.id) ?? listed(listedAs, c.id)?.models ?? const <ModelInfo>[];
    return Source(
      h,
      c.id,
      c.provider,
      c.name,
      providerName(c.provider),
      [
        if (why == null)
          for (final m in all) Offer(h, c.id, c.provider, m),
      ],
      s.modelsOf(c.id) == null ? listed(listedAs, c.id)?.at : null,
      why: why,
    );
  }

  Source program(HarnessInfo h, Connection? c) {
    // Another account has the same, until it has said otherwise.
    final l = (c == null ? null : listed(h.id, c.id)) ?? listed(h.id, null);
    return Source(
      h.id,
      c?.id,
      null,
      h.name,
      c != null
          ? c.name
          : h.own
          ? 'your own program'
          : '',
      [
        Offer(h.id, c?.id, null, const ModelInfo('')),
        for (final m in l?.models ?? const <ModelInfo>[]) Offer(h.id, c?.id, null, m),
      ],
      l?.at,
    );
  }

  return [
    if (harness == null || runsAccounts(s, harness))
      for (final c in s.own) account(c, harness ?? runner),
    for (final h in s.harnesses)
      if (h.program != null && !h.runsAccounts && (harness == null || harness == h.id)) ...[
        program(h, null),
        for (final c in s.accountsOf(h.id)) program(h, c),
      ],
  ];
}

/// As they are offered: what was used last first, without what is hidden. [chosen] is there in any
/// case.
List<Offer> arranged(List<Offer> all, Prefs p, {String? chosen}) {
  final fit = [
    for (final o in all)
      if (o.key == chosen || !p.hidden.contains(o.key)) o,
  ];
  int rank(Offer o) {
    final used = p.used.indexOf(o.key);
    return used < 0 ? p.used.length : used;
  }

  final at = {for (final (i, o) in fit.indexed) o.key: i};
  return fit..sort((a, b) {
    final by = rank(a).compareTo(rank(b));
    return by != 0 ? by : at[a.key]!.compareTo(at[b.key]!);
  });
}

/// How large a window is, as people say it.
String contextName(int tokens) {
  final m = tokens / 1000000;
  return tokens >= 950000
      ? '${m.toStringAsFixed((m - m.round()).abs() < .05 ? 0 : 1)}M'
      : '${(tokens / 1000).round()}K';
}

/// What is known of the model that is chosen, if it is in a list or has been asked about.
ModelInfo? infoOf(HostStore s, String harness, String? connection, String model) => model.isEmpty
    ? null
    : [
            for (final x in sourcesOf(s, harness: harness))
              if (x.connection == connection) ...x.models,
          ].where((o) => o.model.id == model).firstOrNull?.model ??
          (connection == null ? null : s.aboutOf(connection, model));

/// How hard a model is to try, as its provider calls it.
String effortName(String e) => switch (e) {
  '' => 'Default',
  'none' => 'None',
  'minimal' => 'Minimal',
  'low' => 'Low',
  'medium' => 'Medium',
  'high' => 'High',
  'xhigh' => 'Extra high',
  'max' => 'Max',
  _ => oneLine(e, 20),
};
