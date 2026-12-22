import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../transcript/safe_text.dart';
import '../ui/prefs.dart';

/// What the system is asked to show: names, and nothing of what is asked, said or answered. It is seen
/// on a locked screen, and by whoever stands beside.
@immutable
class Note {
  const Note(this.id, this.title, this.body, {this.sound = false});
  final int id;
  final String title, body;
  final bool sound;
  @override
  bool operator ==(Object other) =>
      other is Note &&
      other.id == id &&
      other.title == title &&
      other.body == body &&
      other.sound == sound;
  @override
  int get hashCode => Object.hash(id, title, body, sound);
  @override
  String toString() => 'Note($id, $title, $body${sound ? ', with sound' : ''})';
}

/// What there is to do after a look at what waits.
typedef Tellings = ({List<Note> show, List<int> withdraw, int badge});

/// What the window has before its person.
typedef Sight = ({bool attended, String? session, String? agent});

/// One thing that waited, wherever it is asked.
typedef _Key = (String session, String agent, Need need, Object which);

/// Of one kind that come together.
class _Kind {
  final recent = <(DateTime, int)>[];

  /// The one that stands for many, what it is of, and since when.
  int? all;
  final of = <_Key>{};
  DateTime? since;
}

/// Decides what a person is told of outside the window, and what is taken back. It knows no system and
/// no clock but what it is given.
class Gate {
  /// Whether what was there at first has been taken in. It was there before: nobody is told.
  bool _seeded = false;

  /// What has been told, or need not be, the oldest first: [most], or all that wait if they are more.
  final _known = <_Key>{};
  static const most = 1000;

  /// What is shown now, by its number, and what each leads to.
  final _shown = <int, List<Waits>>{};
  final _numbers = <_Key, int>{};
  final _kinds = {false: _Kind(), true: _Kind()};
  int _next = 0;

  @visibleForTesting
  int get known => _known.length;
  @visibleForTesting
  int get shown => _shown.length;

  /// More than this many within [together] are one.
  static const few = 3;
  static const together = Duration(seconds: 2);

  /// The host was away: what it says first is no news.
  void seed() => _seeded = false;

  /// Where a press leads. Null: that has gone.
  Waits? placeOf(int id) => _shown[id]?.firstOrNull;

  static _Key _keyOf(Waits w) => (
    w.session,
    w.agent,
    w.need,
    switch (w.need) {
      Need.asks => w.request,
      Need.question => w.question,
      _ => w.at,
    },
  );

  static String _what(Need n) => switch (n) {
    Need.asks => 'asks',
    Need.question => 'wants to know something',
    Need.failed => 'failed',
    Need.limit => 'has reached a limit',
    Need.cut => 'was cut short',
    Need.finished => 'has finished',
    Need.unknown => 'needs you',
  };

  Tellings take(
    List<Waits> needs, {
    required DateTime now,
    required Sight sight,
    required Prefs prefs,
    required String Function(Waits) folder,
  }) {
    final show = <Note>[], withdraw = <int>[];
    // What is snoozed is neither told nor known: it is told when it is back.
    final here = {
      for (final w in needs)
        if (!w.snoozed) _keyOf(w): w,
    };
    for (final w in needs) {
      if (w.snoozed) _known.remove(_keyOf(w));
    }
    for (final MapEntry(:key, :value) in _numbers.entries.toList()) {
      if (here.containsKey(key)) continue;
      _numbers.remove(key);
      final left = _shown[value]?..removeWhere((w) => _keyOf(w) == key);
      if (left != null && left.isEmpty) {
        _shown.remove(value);
        withdraw.add(value);
      }
    }
    for (final MapEntry(:key, value: w) in here.entries) {
      if (_known.contains(key)) continue;
      _known.add(key);
      if (_known.length > most) {
        // What still waits would be told again.
        final gone = _known.where((k) => !here.containsKey(k)).firstOrNull;
        if (gone != null) _known.remove(gone);
      }
      final done = w.need == Need.finished;
      final tell = done ? prefs.tellDone : prefs.tellNeeds;
      final seen = sight.attended && sight.session == w.session && sight.agent == w.agent;
      if (!_seeded || seen || tell == Tell.off) continue;
      _tell(_kinds[done]!, key, w, now, tell, prefs, folder, show, withdraw, done: done);
    }
    _seeded = true;
    final badge = prefs.tellNeeds == Tell.off
        ? 0
        : needs.where((w) => w.need != Need.finished && !w.snoozed).length;
    return (show: show, withdraw: withdraw, badge: badge);
  }

  void _tell(
    _Kind kind,
    _Key key,
    Waits w,
    DateTime now,
    Tell tell,
    Prefs prefs,
    String Function(Waits) folder,
    List<Note> show,
    List<int> withdraw, {
    required bool done,
  }) {
    kind.recent.removeWhere((r) => now.difference(r.$1) > together);
    if (kind.since case final s? when now.difference(s) > together) {
      kind
        ..all = null
        ..since = null
        ..of.clear();
    }
    final sound = tell == Tell.sound;
    if (kind.all == null && kind.recent.length < few) {
      final id = _next++;
      kind.recent.add((now, id));
      _shown[id] = [w];
      _numbers[key] = id;
      final name = w.name.isEmpty ? 'An agent' : oneLine(literal(w.name), 40);
      final body = prefs.tellNames && w.title.isNotEmpty
          ? oneLine(literal(w.title), 80)
          : folder(w);
      show.add(Note(id, '$name ${_what(w.need)}', body, sound: sound));
      return;
    }
    // One stands for all that came together: those that are shown already give way to it.
    final fresh = kind.all == null;
    final id = kind.all ??= _next++;
    kind.since = now;
    final all = _shown.putIfAbsent(id, () => []);
    for (final (_, was) in kind.recent) {
      final gone = _shown.remove(was);
      if (gone == null) continue;
      all.addAll(gone);
      for (final g in gone) {
        _numbers[_keyOf(g)] = id;
      }
      if (show.any((n) => n.id == was)) {
        show.removeWhere((n) => n.id == was);
      } else {
        withdraw.add(was);
      }
    }
    kind.recent.clear();
    all.add(w);
    _numbers[key] = id;
    final agents = {for (final x in all) (x.session, x.agent)}.length;
    final words = done ? '$agents agents have finished' : '$agents agents need you';
    show
      ..removeWhere((n) => n.id == id)
      // It sounds once.
      ..add(Note(id, words, '', sound: sound && fresh));
  }
}

/// Whether the system shows what it is asked to.
enum Allowed {
  yes,

  /// Its person said no, in the system's settings or when it asked.
  no,

  /// It has not asked them.
  unasked,

  /// It shows nothing of the kind to a program like this, but the window's entry in the taskbar can
  /// flash.
  flashes,

  /// Nothing there shows any.
  none,
}

/// What the system does for it. Tests put their own in its place: no test raises one on a desktop.
abstract interface class Notices {
  Future<Allowed> allowed();

  /// Has the system ask its person. Only when they have turned it on.
  Future<Allowed> ask();
  void show(Note n);
  void withdraw(int id);
  void badge(int n);

  /// Raises the window.
  void raise();
  void listen(void Function(int id) pressed);
  void stop();
}

/// As the window's own code in macos, linux and windows does it.
class SystemNotices implements Notices {
  static const _channel = MethodChannel('axiom/told');

  static Future<Object?> _call(String what, [Object? args]) async {
    try {
      return await _channel.invokeMethod<Object?>(what, args);
    } on PlatformException catch (e) {
      debugPrint('notices: ${e.message}');
    } on MissingPluginException {
      // Nothing there does it.
    }
    return null;
  }

  static Allowed _of(Object? v) =>
      Allowed.values.where((a) => a.name == v).firstOrNull ?? Allowed.none;

  @override
  Future<Allowed> allowed() async => _of(await _call('allowed'));
  @override
  Future<Allowed> ask() async => _of(await _call('ask'));
  @override
  void show(Note n) =>
      unawaited(_call('show', {'id': n.id, 'title': n.title, 'body': n.body, 'sound': n.sound}));
  @override
  void withdraw(int id) => unawaited(_call('withdraw', id));
  @override
  void badge(int n) => unawaited(_call('badge', n));
  @override
  void raise() => unawaited(_call('raise'));
  @override
  void listen(void Function(int id) pressed) => _channel.setMethodCallHandler((call) async {
    if (call case MethodCall(method: 'pressed', arguments: final int id)) pressed(id);
  });
  @override
  void stop() => _channel.setMethodCallHandler(null);
}

/// Tells a person, outside the window, what the host says that waits for them. It follows the store and
/// not what is drawn: a window that is hidden draws nothing.
class Teller {
  Teller(
    this.store,
    this.notices,
    this.prefs, {
    required this.sight,
    required this.onAnswer,
    this.now = DateTime.now,
  }) {
    store.addListener(_look);
    prefs.addListener(_look);
    notices.listen(_pressed);
    _look();
  }
  final HostStore store;
  final Notices notices;
  final ValueListenable<Prefs> prefs;
  final Sight Function() sight;
  final void Function(Waits) onAnswer;
  final DateTime Function() now;
  final gate = Gate();
  List<Waits>? _last;
  Prefs? _with;
  int _badge = 0;

  void _look() {
    if (store.phase != HostPhase.connected) {
      // What it says when it is back is where it was, not what happens.
      gate.seed();
      _last = null;
      return;
    }
    // The store tells of everything; only another list, or another choice, is of interest. Before the
    // first has come there is none.
    if (!store.needsKnown) return;
    if (identical(store.needs, _last) && prefs.value == _with) return;
    _last = store.needs;
    _with = prefs.value;
    final t = gate.take(
      store.needs,
      now: now(),
      sight: sight(),
      prefs: prefs.value,
      folder: _folder,
    );
    t.withdraw.forEach(notices.withdraw);
    t.show.forEach(notices.show);
    if (t.badge != _badge) notices.badge(_badge = t.badge);
  }

  String _folder(Waits w) {
    final at = store.sessions.where((s) => s.id == w.session).firstOrNull?.workspace;
    if (at == null) return '';
    return oneLine(
      literal(at.split(RegExp(r'[/\\]')).lastWhere((x) => x.isNotEmpty, orElse: () => at)),
      80,
    );
  }

  void _pressed(int id) {
    notices.raise();
    if (gate.placeOf(id) case final w?) onAnswer(w);
  }

  void dispose() {
    store.removeListener(_look);
    prefs.removeListener(_look);
    notices.stop();
  }
}
