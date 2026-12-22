import 'package:flutter/foundation.dart';

import '../transcript/markdown.dart';
import '../transcript/safe_text.dart';
import 'proto.dart';

/// One item of a transcript. Notifies when its own text or state changes, and only then.
class ItemModel extends ChangeNotifier {
  ItemModel(this.id, this.agent, this.run, this.kind, String name, this.args, {this.argsCut = 0})
    : name = oneLine(name, 60);
  final String id, agent, run, name;
  final ItemKind kind;
  final Object? args;
  Object? result;

  /// Bytes that were too many for the host to keep.
  final int argsCut;
  int resultCut = 0;
  Outcome? outcome;
  bool get open => outcome == null;

  /// For prose, beside its source.
  late final MarkdownDoc doc = MarkdownDoc();
  final StringBuffer _plain = StringBuffer();

  /// A running hash of the text so far: an ended item's text is compared with what was streamed
  /// without putting that together.
  int _length = 0, _hash = 0;
  String? _ended;
  bool get rich => switch (kind) {
    ItemKind.prose || ItemKind.prompt || ItemKind.reasoning || ItemKind.plan => true,
    _ => false,
  };
  String get plain => _ended ?? (_now ??= _plain.toString());

  /// What [plain] was last, until more comes: it is asked on every build of its row.
  String? _now;

  /// What was said, as it was written: Markdown, with whatever hides in it.
  String get source => plain;

  static int _fold(int h, String t) {
    for (var i = 0; i < t.length; i++) {
      h = (h * 31 + t.codeUnitAt(i)) & 0x3FFFFFFFFFFF;
    }
    return h;
  }

  void _append(String t) {
    _length += t.length;
    _hash = _fold(_hash, t);
    if (rich) doc.append(t);
    _plain.write(t);
    _now = null;
  }

  void _end(ItemEnded e) {
    outcome = e.outcome;
    result = e.result;
    resultCut = e.resultCut;
    if (rich) {
      // `text` is authoritative: if what was streamed differs in any way, it replaces it.
      if (_length != e.text.length || _hash != _fold(0, e.text)) {
        doc.reset();
        doc.append(e.text);
      }
      doc.finish();
    }
    _ended = e.text;
    _plain.clear();
    _now = null;
  }

  void _changed() => notifyListeners();
}

/// Something said to an agent that it has not heard.
class Waiting {
  const Waiting(this.item, {this.after = false});
  final ItemModel item;

  /// Until the turn it is in is over.
  final bool after;

  /// Another agent said it: it is not a person's to take back.
  bool get others => item.name.isNotEmpty;
}

class AgentModel extends ChangeNotifier {
  AgentModel(
    this.id,
    String name,
    this.execution,
    this.parent,
    this.since, {
    this.access,
    this.apart = false,
  }) : name = oneLine(name, 60);
  final String id, name;
  Execution execution;

  /// Null: an agent that does nothing here, as a replayed one.
  Access? access;

  /// It works in a copy of the folder of its own.
  final bool apart;

  /// It ran in Axiom's own loop, in a session of before decision 0023: what it did is read, and it
  /// cannot be spoken to, changed or told by another.
  bool get loop => execution.harness == 'axiom';

  /// The run it is in.
  String? run;
  final String? parent;
  final int since;
  AgentPhase phase = AgentPhase.waiting;
  ItemModel? last;

  /// What it says that it means to do. Its claim, and nothing more.
  List<Todo> steps = const [];
  String? stepsText;
  bool get plans => steps.isNotEmpty || stepsText != null;
  double? context;
  Known contextKnown = Known.unknown;

  /// How its last run ended, if it ended badly; what the provider or harness said.
  Outcome? ended;
  String? error;
  final List<ItemModel> items = [];

  /// What has been said to it and it has not heard, in order. It is not among [items] until it is
  /// heard: it stands there where it was.
  List<Waiting> waits = const [];

  /// What was taken back: ↑ brings it again.
  final List<String> _taken = [];

  /// The names of what was said to it last, as those who said it gave them.
  final Set<String> named = {};
  void _name(String key) {
    named.add(key);
    if (named.length > 64) named.remove(named.first);
  }

  /// Whether its program hears words while it works; unknown until it has said so.
  Hears hears = Hears.unknown;

  /// Counts what has gone from [items] after it was shown: whoever goes along with them begins anew.
  int gone = 0;

  void _wait(String item, bool after, Set<String> fresh) {
    if (waits.indexWhere((w) => w.item.id == item) case final at when at >= 0) {
      waits = [...waits]..[at] = Waiting(waits[at].item, after: after);
      return;
    }
    // It was said this moment, or is waiting again: near the end.
    final at = items.lastIndexWhere((i) => i.id == item);
    if (at < 0) return;
    final i = items.removeAt(at);
    if (!fresh.contains(item)) gone++;
    // It is at nothing new because of it, unless there was nothing before.
    if (identical(last, i)) last = items.lastOrNull ?? i;
    waits = [...waits, Waiting(i, after: after)];
  }

  void _heard(List<String> heard) {
    final now = [
      for (final w in waits)
        if (heard.contains(w.item.id)) w.item,
    ];
    if (now.isEmpty) return;
    items.addAll(now);
    last = now.last;
    waits = [...waits.where((w) => !heard.contains(w.item.id))];
  }

  void _takenBack(String item) {
    final w = waits.where((w) => w.item.id == item).firstOrNull;
    if (w == null) return;
    waits = [...waits.where((x) => !identical(x, w))];
    if (identical(last, w.item)) last = items.lastOrNull;
    _taken.add(w.item.source);
    if (_taken.length > 20) _taken.removeAt(0);
  }

  /// It goes on from another's conversation: those items are its own too. Of a branch of Axiom's own
  /// loop, in sessions of before decision 0023.
  void _goesOn(AgentModel of, Branched from) {
    final at = of.items.indexWhere((i) => i.id == from.item);
    if (at < 0) return;
    items.addAll(of.items.take(from.kept ? at + 1 : at));
    last = items.lastOrNull;
    items.add(
      ItemModel('$id from', id, '', ItemKind.notice, '', null)
        ..outcome = Outcome.completed
        .._ended = 'Branched from ${of.name}',
    );
  }

  /// What its person has said to it, the last first, the same only once in a row.
  List<String> get said {
    final all = <String>[
      for (final w in waits.reversed)
        if (!w.others) w.item.source,
    ];
    all.addAll(_taken.reversed);
    for (final i in items.reversed) {
      if (i.kind != ItemKind.prompt || i.name.isNotEmpty || i.open) continue;
      if (all.isEmpty || all.last != i.source) all.add(i.source);
      if (all.length == 200) break;
    }
    return all;
  }

  void _changed() => notifyListeners();
}

class RequestModel {
  const RequestModel(this.opened);
  final RequestOpened opened;
}

/// A session, rebuilt from its events. [apply] takes a whole batch and notifies each listener at
/// most once for it.
class SessionModel extends ChangeNotifier {
  SessionModel(this.id);
  final String id;
  String title = '';
  String? workspace;

  /// Follow from here after a reconnect.
  int seq = 0;
  int unknown = 0;

  /// Set when the host cannot read or write the session.
  String? fault;

  /// False until the host has sent what it had.
  bool loaded = false;
  final Map<String, AgentModel> agents = {};
  final Map<String, ItemModel> _open = {};

  /// Items that began in what is applied now: nobody has shown them yet.
  final _fresh = <String>{};
  final Map<String, String> _runs = {};
  final Map<String, RequestModel> requests = {};

  void apply(List<Event> events) {
    _fresh.clear();
    final items = <ItemModel>{}, touched = <AgentModel>{};
    var self = !loaded;
    loaded = true;
    for (final e in events) {
      // Never twice: a follow may overlap what is already here.
      if (e.seq <= seq) continue;
      seq = e.seq;
      self = _one(e, items, touched) || self;
    }
    for (final i in items) {
      i._changed();
    }
    for (final a in touched) {
      a._changed();
    }
    if (self) notifyListeners();
  }

  void failed(String words) {
    fault = words;
    notifyListeners();
  }

  /// True if the session itself changed.
  bool _one(Event e, Set<ItemModel> items, Set<AgentModel> touched) {
    switch (e.body) {
      case SessionCreated(:final title, :final workspace):
        this.title = oneLine(title);
        this.workspace = workspace;
        return true;
      case SessionTitled(:final title):
        this.title = oneLine(title);
        return true;
      case AgentAdded(
        :final agent,
        :final name,
        :final execution,
        :final parent,
        :final access,
        :final apart,
        :final from,
      ):
        final a = AgentModel(agent, name, execution, parent, e.at, access: access, apart: apart);
        if (from != null) {
          if (agents[from.agent] case final of?) a._goesOn(of, from);
        }
        agents[agent] = a;
        return true;
      case AgentChanged(:final agent, :final execution, :final access):
        if (agents[agent] case final a?) {
          a
            ..execution = execution
            ..access = access;
          touched.add(a);
          return true;
        }
      case AgentStateChanged(:final agent, :final state):
        if (agents[agent] case final a?) {
          a.phase = state;
          touched.add(a);
          return true;
        }
      case RunStarted(:final run, :final agent):
        _runs[run] = agent;
        if (agents[agent] case final a?) {
          a
            ..run = run
            ..ended = null
            ..error = null;
          touched.add(a);
        }
        return true;
      case RunEnded(:final run, :final outcome, :final error):
        if (agents[_runs.remove(run)] case final a?) {
          a
            ..run = null
            ..ended = outcome
            ..error = error == null ? null : visible(error);
          // Whatever its last state said, nothing of it runs any more.
          if (a.phase == AgentPhase.running || a.phase == AgentPhase.asking) {
            a.phase = switch (outcome) {
              Outcome.completed => AgentPhase.done,
              Outcome.failed => AgentPhase.failed,
              _ => AgentPhase.paused,
            };
          }
          touched.add(a);
        }
        return true;
      case ItemStarted(
        :final item,
        :final agent,
        :final run,
        :final kind,
        :final name,
        :final args,
        :final argsCut,
        :final key,
      ):
        final a = agents[agent];
        if (a == null) {
          unknown++;
          return false;
        }
        final i = ItemModel(item, agent, run, kind, name, args, argsCut: argsCut);
        _open[item] = i;
        _fresh.add(item);
        if (key != null) a._name(key);
        a.items.add(i);
        a.last = i;
        touched.add(a);
      case ItemDelta(:final item, :final text):
        if (_open[item] case final i?) {
          i._append(text);
          items.add(i);
        }
      case final ItemEnded b:
        if (_open.remove(b.item) case final i?) {
          i._end(b);
          items.add(i);
          if (agents[i.agent] case final a?) touched.add(a);
        }
      case final RequestOpened b:
        requests[b.request] = RequestModel(b);
        return true;
      case RequestClosed(:final request):
        requests.remove(request);
        return true;
      case UsageReported(:final agent, :final usage, :final provenance, :final cut):
        // An answer that broke off says nothing of how full the context is.
        if (agents[agent] case final a? when !cut) {
          a
            ..context = usage.context
            ..contextKnown = provenance;
          touched.add(a);
        }
      case TodoSaid(:final agent, :final steps, :final text):
        if (agents[agent] case final a?) {
          a
            ..steps = steps
            ..stepsText = text;
          touched.add(a);
        }
      case PromptWaits(:final agent, :final item, :final after):
        if (agents[agent] case final a?) {
          a._wait(item, after, _fresh);
          touched.add(a);
        }
      case PromptHeard(:final agent, items: final heard):
        if (agents[agent] case final a?) {
          a._heard(heard);
          touched.add(a);
        }
      case PromptTaken(:final agent, :final item):
        if (agents[agent] case final a?) {
          a._takenBack(item);
          touched.add(a);
        }
      case AgentHears(:final agent, :final how):
        if (agents[agent] case final a?) {
          a.hears = how;
          touched.add(a);
        }
      case UnknownBody():
        unknown++;
    }
    return false;
  }
}
