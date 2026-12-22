import 'dart:async';
import 'dart:isolate';

import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/search.dart';
import '../host/session_model.dart';
import '../transcript/asked.dart';
import '../transcript/find_here.dart';

/// Goes to something that was said, once its session is open and has come as far as that. The last
/// one that was asked for is gone to, and none once its person has opened another session.
class GoesTo {
  GoesTo(this.store);
  final HostStore store;
  int _asked = 0;
  Completer<ItemModel?>? _waits;

  /// How long nothing may come of a session before it is not waited for any more.
  static const patience = Duration(seconds: 15);

  /// The session is open. False: it is not there.
  Future<bool> call(String session, FoundSaid p) async {
    leave();
    final asked = _asked, m = store.current;
    if (m == null || m.id != session) return true;
    bool over() => asked != _asked || !identical(store.current, m);
    final i = await _come(m, p, over);
    if (over()) return true;
    // What has not been heard stands at the end of the conversation, where one is already.
    if (i == null) return m.agents[p.agent]?.waits.any((w) => w.item.id == p.item) ?? false;
    final part = await _partOf(i, p);
    // It is drawn with one of the next frames: the conversation of this agent may not be yet.
    for (var n = 0; n < 10; n++) {
      if (over()) return true;
      if (m.agents[p.agent] case final a? when goToPart(a, i, part)) return true;
      WidgetsBinding.instance.scheduleFrame();
      await WidgetsBinding.instance.endOfFrame;
    }
    return false;
  }

  /// Nothing is gone to any more.
  void leave() {
    _asked++;
    if (_waits case final w? when !w.isCompleted) w.complete(null);
  }

  Future<ItemModel?> _come(SessionModel m, FoundSaid p, bool Function() over) async {
    final done = _waits = Completer<ItemModel?>();
    Timer? late;
    AgentModel? a;
    void look() {
      if (done.isCompleted) return;
      // A session says only that it has an agent, and the agent what is said.
      if (a == null) (a = m.agents[p.agent])?.addListener(look);
      final i = a?.items.where((i) => i.id == p.item).firstOrNull;
      if (i != null && i.endedSeq > 0 || over()) return done.complete(i);
      // A long history comes in pages, and each is a reason to go on.
      late?.cancel();
      late = Timer(patience, () => done.isCompleted ? null : done.complete(null));
    }

    m.addListener(look);
    look();
    try {
      return await done.future;
    } finally {
      late?.cancel();
      m.removeListener(look);
      a?.removeListener(look);
    }
  }

  /// Which of its parts holds what was marked; the first, if that cannot be told.
  static Future<int> _partOf(ItemModel i, FoundSaid p) async {
    final m = p.marks.firstOrNull;
    if (m == null) return 0;
    final words = p.snippet.substring(m.$1, m.$2), parts = partsOf(i);
    return (await _search(parts, words)).firstOrNull?.$2 ?? 0;
  }

  static Future<List<Place>> _search(List<String> parts, String words) =>
      Isolate.run(() => placesOf([parts], words));
}
