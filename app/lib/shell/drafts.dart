import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import '../patterns/ask_card.dart';
import '../patterns/completion.dart';
import 'attach.dart';
import 'check.dart' show Decided;
import 'drafts_file.dart';
import 'remarks.dart';

/// What a person is writing to one agent, and what went wrong with it. It outlives the part of the
/// window it is written in.
class Draft {
  final text = TextEditingController();
  final problem = ValueNotifier<String?>(null);

  /// Where it is written.
  final focus = FocusNode();

  /// What is said about files and lines, and goes with it.
  final remarks = Remarks();

  /// Files that go with it. Not kept when the window closes.
  final enclosed = Enclosures();

  /// What became of what others found in the agent's work.
  final decided = Decided();
  String? _said, _key;
  List<String> _with = const [];

  /// It was sent, and the window went before it was answered: whether it was heard is not known here.
  bool _unsure = false;

  /// Told when there is something else to keep.
  VoidCallback? _changed;

  /// The name that saying [s] has: the same one if it is said again because nobody answered, so that
  /// it is heard once. [box]: what stays in the box until it is answered, where it is sent with more
  /// than was written there.
  String keyFor(String s, {String? box, List<String> with_ = const []}) {
    if (s != _said || !listEquals(_with, with_)) _key = freshKey();
    _with = with_;
    _said = s;
    _left = box;
    _away = true;
    _changed?.call();
    return _key!;
  }

  /// Adds to what is being written.
  void add(String more) {
    final was = text.text.trimRight();
    final all = was.isEmpty ? more : '$was\n\n$more';
    text.value = TextEditingValue(
      text: all,
      selection: TextSelection.collapsed(offset: all.length),
    );
  }

  /// Names a file where one is writing; false if it cannot be named so that it is understood.
  bool mention(String path) {
    final words = mentionOf(path);
    if (words == null) return false;
    final v = text.value, sel = v.selection;
    text.value = sel.isValid
        ? putWord(v, words, sel.start, sel.end)
        : putWord(v, words, v.text.length, v.text.length);
    return true;
  }

  /// It was heard: the same words again are said again.
  void heard() {
    _said = _key = null;
    _unsure = _away = false;
    _changed?.call();
  }

  /// It was sent and is not answered yet: it is not in the box.
  bool _away = false;

  /// But for this, which is part of what was sent.
  String? _left;

  /// It could not be said, and is in the box again.
  void back() {
    _away = false;
    _changed?.call();
  }

  /// The agent has been told these, by name: what was put back for want of an answer goes.
  void told(bool Function(String key) names) {
    if (!_unsure || _key == null || !names(_key!)) return;
    if (text.text == _said) {
      text.clear();
    } else if (text.text.startsWith('$_said\n\n')) {
      text.text = text.text.substring(_said!.length + 2);
    }
    heard();
  }

  bool get unsure => _unsure;

  /// It is more than is kept when the window closes.
  bool get tooLong =>
      text.text.length > DraftsFile.each ~/ 3 && _as(('', '')).size > DraftsFile.each;

  Kept _as((String, String) id) => Kept(
    id.$1,
    id.$2,
    // What is in the box and on its way is kept once.
    _away && _left != null && text.text.trim() == _left ? '' : text.text,
    DateTime.now().millisecondsSinceEpoch,
    said: _said,
    key: _said == null ? null : _key,
    away: _said != null && _away,
  );

  void _restore(Kept k) {
    _said = k.said;
    _key = k.key;
    _unsure = k.said != null && k.key != null;
    // While it was on its way it was not in the box; what is there was written after it.
    text.text = [
      if (k.away) k.said ?? '',
      if (!k.away || k.text.trim().isNotEmpty) k.text,
    ].join('\n\n');
  }

  void dispose() {
    text.dispose();
    problem.dispose();
    focus.dispose();
    remarks.dispose();
    enclosed.dispose();
    decided.dispose();
  }
}

/// A name nothing else has.
String freshKey() {
  final r = Random.secure();
  return [for (var i = 0; i < 16; i++) r.nextInt(256).toRadixString(16).padLeft(2, '0')].join();
}

/// The drafts of all agents: as long as the window is open, and beyond it where there is a file for
/// them and their person wants that.
class Drafts {
  Drafts([this.file]);
  final DraftsFile? file;
  final _all = <(String, String), Draft>{};

  /// The words of all of them, also of those nobody has looked at for long.
  final KeptDrafts _kept = {};
  final _dirty = <(String, String)>{};
  bool _keeps = false, _asked = false, _gone = false;
  Timer? _soon;
  DateTime? _since;
  Future<void> _last = Future.value();

  /// So many have a field of their own; the words of others wait to be looked at again.
  static const most = 64;

  /// And so many at all, where something said about lines goes with each.
  static const atAll = 256;

  /// Written so long after the last change, and at least so often while it goes on.
  static const after = Duration(milliseconds: 500), atLeast = Duration(seconds: 5);

  static const _start = ('', '');

  /// What was written on the page a new session begins on.
  (String text, String folder)? get start => switch (_kept[_start]) {
    final k? => (k.text, k.folder),
    null => null,
  };
  set start((String, String)? now) {
    final (text, folder) = now ?? ('', '');
    final k = _kept[_start];
    if (k?.text == text && k?.folder == folder || k == null && text.trim().isEmpty) return;
    _keep(Kept.start(text, folder, DateTime.now().millisecondsSinceEpoch));
  }

  /// Whether they outlive the window. The first yes reads what was kept; a no takes it away.
  void keep(bool yes) {
    if (yes == _keeps && _asked || file == null) return;
    _keeps = yes;
    _asked = true;
    if (!yes) {
      _soon?.cancel();
      _since = null;
      _dirty.clear();
      // After what is being written now, or it would come back.
      _last = _last.then((_) => _keeps ? null : file!.remove());
      return;
    }
    // What has been written here meanwhile is newer.
    _dirty.addAll(_kept.keys);
    for (final MapEntry(:key, :value) in file!.read().entries) {
      _kept.putIfAbsent(key, () => value);
    }
    _later();
  }

  Draft of(String session, String agent) {
    final id = (session, agent);
    final d = _all.remove(id) ?? _made(id);
    _all[id] = d;
    if (_all.length > most) {
      final old = _all.entries.take(_all.length - 1);
      // Words are kept in the file and come back with it; what is said about lines is not.
      final free = old.where((e) => e.value.remarks.said.isEmpty && e.value.enclosed.isEmpty);
      final drop =
          free.where((e) => e.value.text.text.isEmpty).firstOrNull ??
          free.firstOrNull ??
          (_all.length > atAll ? old.first : null);
      if (drop != null) {
        _all.remove(drop.key);
        drop.value._changed = null;
        // It may be on the screen for this frame still.
        WidgetsBinding.instance.addPostFrameCallback((_) => drop.value.dispose());
      }
    }
    return d;
  }

  Draft _made((String, String) id) {
    final d = Draft();
    if (_kept[id] case final k?) d._restore(k);
    var was = d.text.text;
    d._changed = () {
      was = d.text.text;
      _keep(d._as(id));
    };
    d.text.addListener(() {
      // The caret has only moved.
      if (d.text.text != was) d._changed?.call();
    });
    d.focus.addListener(() {
      if (!d.focus.hasFocus) unawaited(flush());
    });
    return d;
  }

  void _keep(Kept k) {
    if (_gone) return;
    k.empty ? _kept.remove(k.id) : _kept[k.id] = k;
    if (!_keeps) return;
    _dirty.add(k.id);
    _later();
  }

  void _later() {
    if (_dirty.isEmpty) return;
    final since = _since ??= DateTime.now();
    if (_soon != null && DateTime.now().difference(since) >= atLeast) return;
    _soon?.cancel();
    _soon = Timer(after, () => unawaited(flush()));
  }

  /// What is to be written; one that is empty now goes from the file.
  List<Kept> _take() {
    _soon?.cancel();
    _soon = _since = null;
    final at = DateTime.now().millisecondsSinceEpoch;
    final all = [for (final id in _dirty) _kept[id] ?? Kept(id.$1, id.$2, '', at)];
    _dirty.clear();
    return all;
  }

  /// Writes what has changed, one time after another. Until its turn comes it counts as changed: if
  /// the window goes before, [flushNow] has it.
  Future<void> flush() {
    if (!_keeps || _dirty.isEmpty) return _last;
    return _last = _last.then((_) async {
      if (!_keeps || _dirty.isEmpty) return;
      await file!.putLater(_writing = _take());
      _writing = const [];
    });
  }

  /// What another isolate writes now.
  List<Kept> _writing = const [];

  /// The same before this returns: the window is about to go. What is being written goes first, or
  /// it would be older and come later.
  void flushNow() {
    if (!_keeps) return;
    final before = _writing.isEmpty || file!.waitForLater() ? const <Kept>[] : _writing;
    if (before.isNotEmpty || _dirty.isNotEmpty) file!.put([...before, ..._take()]);
  }

  /// Its session was deleted: nothing of what was being written there is kept.
  void forget(String session) {
    for (final MapEntry(:key, :value) in _all.entries.toList()) {
      if (key.$1 == session) value.text.clear();
    }
    for (final id in _kept.keys.where((id) => id.$1 == session).toList()) {
      _kept.remove(id);
      if (_keeps) _dirty.add(id);
    }
    _later();
  }

  /// What has been chosen of what an agent wants to know, by the question's name.
  final _asks = <String, AskDrafts>{};
  AskDrafts ask(String question, int parts) {
    final d = _asks.remove(question) ?? AskDrafts(parts);
    _asks[question] = d;
    if (_asks.length > most) _letGo(_asks.keys.first);
    return d;
  }

  AskDrafts? asked(String question) => _asks[question];

  /// It was answered, or put away.
  void done(String question) => _letGo(question);

  void _letGo(String question) {
    final d = _asks.remove(question);
    if (d == null) return;
    // It may be on the screen for this frame still.
    WidgetsBinding.instance.addPostFrameCallback((_) => d.dispose());
  }

  void dispose() {
    flushNow();
    _gone = true;
    _soon?.cancel();
    for (final d in _asks.values) {
      d.dispose();
    }
    for (final d in _all.values) {
      d.dispose();
    }
  }
}
