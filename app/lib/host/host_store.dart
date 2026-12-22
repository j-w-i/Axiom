import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';

import 'arranged.dart';
import 'deed.dart';
import 'earlier.dart';
import 'filled.dart';
import 'git.dart';
import 'gone.dart';
import 'link.dart';
import 'proto.dart';
import 'pulls.dart';
import 'schedule.dart';
import 'search.dart';
import 'session_model.dart';

/// Where the host keeps its files. Mirrors `paths.rs`.
class HostPaths {
  HostPaths(this.data);
  static HostPaths? discover([Map<String, String>? env]) {
    final e = env ?? Platform.environment;
    String? v(String k) => (e[k] ?? '').isEmpty ? null : e[k];
    final data =
        v('AXIOM_DATA') ??
        (Platform.isMacOS
            ? v('HOME')?.let((h) => '$h/Library/Application Support/Axiom')
            : Platform.isWindows
            ? v('LOCALAPPDATA')?.let((h) => '$h\\Axiom')
            : (v('XDG_DATA_HOME') ?? v('HOME')?.let((h) => '$h/.local/share'))?.let(
                (h) => '$h/axiom',
              ));
    return data == null ? null : HostPaths(data);
  }

  final String data;
  String get token => '$data/run/token';

  /// Written by the host: the socket's place depends on the length of the directory's name.
  String get endpointFile => '$data/run/endpoint';
}

extension _Let<T> on T {
  R let<R>(R Function(T) f) => f(this);
}

enum HostPhase { starting, connected, unreachable }

/// Starts the host if none runs, connects, follows, and reconnects. The client's only process
/// (SI-14), and the only place that talks to the host.
class HostStore extends ChangeNotifier {
  HostStore({
    required this.paths,
    required this.binary,
    this.spawn = true,
    this.listEvery = const Duration(seconds: 60),
    this.patience = const Duration(seconds: 30),
  });

  /// How long a host that is there may take to list its sessions.
  final Duration patience;

  /// The host says when the list is another. Ages go on without it, and what it said may be lost.
  final Duration listEvery;
  final HostPaths paths;

  /// The `axiom-host` executable, or null if there is none beside the application.
  final String? binary;
  final bool spawn;

  HostPhase phase = HostPhase.starting;
  String? problem;
  List<SessionInfo> sessions = [];

  /// The list holds the last [listed] sessions; there are older ones.
  bool older = false;
  static const listed = 1000;

  /// What the host found wrong with its journal, if it did.
  String? damaged;

  /// The sessions it cannot read or write, and why.
  Map<String, String> faults = const {};
  SessionModel? current;

  HostLink? _link;
  StreamSubscription<Message>? _sub;
  Timer? _retry, _drainTimer, _list;
  bool _disposed = false, _starting = false;
  int _attempt = 0;
  final _pending = <Event>[];
  int _at = 0;
  bool _scheduled = false;
  final _restarts = <DateTime>[];

  static String? findBinary() {
    final exe = Platform.isWindows ? 'axiom-host.exe' : 'axiom-host';
    final here = File(Platform.resolvedExecutable).parent.path;
    for (final p in ['$here/$exe', '$here/../Resources/$exe']) {
      if (File(p).existsSync()) return p;
    }
    return null;
  }

  Future<void> start() async {
    if (_disposed || _starting) return;
    _starting = true;
    try {
      await _connect();
      _attempt = 0;
    } on Object catch (e) {
      if (!_disposed) _unreachable('$e');
    } finally {
      _starting = false;
    }
  }

  void _unreachable(String why) {
    // What arrived is true whether or not the connection lives; the next follow starts after it.
    _drainAll();
    _drop();
    phase = HostPhase.unreachable;
    problem = why;
    notifyListeners();
    _attempt++;
    final ms = (250 << _attempt.clamp(0, 5)).clamp(250, 8000);
    _retry?.cancel();
    _retry = Timer(Duration(milliseconds: ms), () => unawaited(start()));
  }

  /// Lets go of the connection, whatever state it is in.
  void _drop() {
    needsKnown = false;
    _list?.cancel();
    unawaited(_sub?.cancel());
    _sub = null;
    _link?.close();
    _link = null;
  }

  Future<HostLink> _open() async => HostLink.connect(
    endpoint: await File(paths.endpointFile).readAsString(),
    token: await File(paths.token).readAsString(),
  );

  Future<void> _connect() async {
    HostLink link;
    try {
      link = await _open();
    } on Object {
      final b = binary;
      if (!spawn || b == null) rethrow;
      // Detached: it must outlive this window (PR-14). It exits by itself when idle.
      await Process.start(
        b,
        const ['--idle-exit', '60'],
        environment: {'AXIOM_DATA': paths.data},
        mode: ProcessStartMode.detached,
      );
      link = await _until(_open, const Duration(seconds: 5));
    }
    if (_disposed) return link.close();
    _link = link;
    _sub = link.messages.listen(_message);
    _list?.cancel();
    _list = Timer.periodic(listEvery, (_) {
      if (_link != null && SchedulerBinding.instance.framesEnabled) {
        unawaited(_still(link));
      }
    });
    unawaited(
      link.closed.then((why) {
        if (!_disposed && identical(link, _link)) _unreachable(why);
      }),
    );
    phase = HostPhase.connected;
    problem = null;
    await refresh();
    // Nothing that is shown depends on it.
    unawaited(loadConnections().catchError((_) {}));
    unawaited(loadHarnesses().catchError((_) {}));
    unawaited(loadFolders().catchError((_) {}));
    unawaited(loadLists().catchError((_) {}));
    unawaited(loadTexts().catchError((_) {}));
    unawaited(loadNeeds());
    unawaited(loadPlans());
    if (current case final c? when c.fault == null) await _follow(c);
    notifyListeners();
  }

  static Future<T> _until<T>(Future<T> Function() f, Duration d) async {
    final end = DateTime.now().add(d);
    while (true) {
      try {
        return await f();
      } on Object {
        if (DateTime.now().isAfter(end)) rethrow;
        await Future<void>.delayed(const Duration(milliseconds: 40));
      }
    }
  }

  /// A connection can be dead without an end to it (Windows): a host that does not answer is asked
  /// again on another.
  Future<void> _still(HostLink link) async {
    try {
      await refresh();
    } on LinkClosed catch (e) {
      if (!_disposed && identical(link, _link)) _unreachable(e.why);
    } on Object {
      // It answered; what it said is not this one's business.
    }
  }

  HostLink get _live => _link ?? (throw const LinkClosed('the host is not answering'));

  Future<void> refresh() async {
    final link = _live;
    await _loadSessions(link);
    // Nothing depends on it, and it may be slow.
    unawaited(_status(link));
  }

  int _asked = 0, _shown = 0;
  Future<void> _loadSessions(HostLink link) async {
    final n = ++_asked;
    final r = await link.call('session.list', {'limit': listed}, patience);
    // One that was asked for later has come before it.
    if (_disposed || n < _shown) return;
    _shown = n;
    sessions = [for (final j in r! as List<Object?>) SessionInfo.decode(j! as Json)];
    older = sessions.length >= listed;
    notifyListeners();
    // Nothing depends on it, and it may be slow.
    unawaited(_status(link));
    unawaited(loadSchedules().catchError((_) {}));
  }

  bool _asksList = false, _listAgain = false, _unseenList = false;

  /// The list is another. Asked for once at a time, and not while nobody can see it.
  Future<void> _changed() async {
    if (!SchedulerBinding.instance.framesEnabled) {
      _unseenList = true;
      return;
    }
    if (_asksList) {
      _listAgain = true;
      return;
    }
    _asksList = true;
    try {
      do {
        _listAgain = false;
        await _loadSessions(_live);
      } while (_listAgain && !_disposed);
    } on Object {
      // It is asked for again with the next change, or the next connection.
    } finally {
      _asksList = false;
    }
  }

  /// The window is before its person again.
  void looked() {
    if (!_unseenList) return;
    _unseenList = false;
    unawaited(_changed());
  }

  /// Arranges sessions, all of them or none. Answers how they were before.
  Future<List<Before>> arrange(List<String> sessions, Json act) async {
    final r = await _live.call('session.arrange', {
      if (sessions.isNotEmpty) 'sessions': sessions,
      'act': act,
    });
    final before = [for (final j in r! as List<Object?>) Before.decode(j! as Json)];
    // It is done: a list that fails to come is no failure of it.
    await refresh().catchError((Object _) {});
    return before;
  }

  final _deleting = <String>{};

  /// The open session was deleted by somebody else.
  void Function(String session, String title)? onDeleted;

  /// Deletes a session that is called [title], for good; or says what is to be allowed first.
  Future<Deleted> delete(
    String session,
    String title, {
    bool stop = false,
    bool lose = false,
  }) async {
    _deleting.add(session);
    try {
      final r = await _live.call('session.delete', {
        'session': session,
        'title': title,
        if (stop) 'stop': true,
        if (lose) 'lose': true,
      }, _long);
      final d = Deleted.decode(r! as Json);
      if (d.gone) _left(session);
      return d;
    } finally {
      _deleting.remove(session);
    }
  }

  /// Nothing of a session that is no more is shown.
  void _left(String session) {
    sessions = [
      for (final x in sessions)
        if (x.id != session) x,
    ];
    _kept.remove(session);
    if (current?.id == session) {
      _forget();
      current = null;
    }
    notifyListeners();
  }

  /// Looks for words in all sessions, also in those that are not in [sessions].
  Future<Searched> search(String words) async =>
      Searched.decode((await _live.call('session.search', {'words': words}))! as Json);

  /// After how many days without a word sessions are set aside by themselves; null: they are not.
  Future<int?> asideAfter() async => ((await _live.call('session.rule'))! as Json)['days'] as int?;

  Future<void> setAsideAfter(int? days) => _live.call('session.rule.set', {'days': ?days});

  /// Names a session; with no words, it has the name again that it was made with.
  Future<void> rename(String session, String title) async {
    await _live.call('session.title', {'session': session, 'title': title});
    await refresh().catchError((Object _) {});
  }

  /// The journal is checked in the background after the host starts, so this is asked again.
  Future<void> _status(HostLink link) async {
    Object? s;
    try {
      s = await link.call('host.status');
    } on Object {
      return;
    }
    if (_disposed || !identical(link, _link)) return;
    final d = s is Json ? s['damaged'] : null;
    damaged = d is String ? d : null;
    faults = {
      if (s case {'faults': final List<Object?> all})
        for (final f in all)
          if (f case {'session': final String id, 'words': final String words}) id: words,
    };
    notifyListeners();
  }

  Future<String> create(String title, {String? workspace}) async {
    final r = await _live.call('session.create', {'title': title, 'workspace': ?workspace});
    // It is made: a list that fails to come must not make its person make it again.
    await refresh().catchError((Object _) {});
    return (r! as Json)['session']! as String;
  }

  Future<void> open(String id) async {
    final link = _link;
    if (current case final c? when c.id != id) {
      _kept.remove(c.id);
      _forget();
      if (link != null) unawaited(link.unfollow(c.id).catchError((_) {}));
    }
    if (current?.id != id || current?.fault != null) {
      _forget();
      if (current != null && link != null && current!.id == id) {
        unawaited(link.unfollow(id).catchError((_) {}));
      }
      current = SessionModel(id);
    }
    notifyListeners();
    if (link != null) await _follow(current!);
  }

  /// A folder was asked for in a terminal. It is shown as where a session could begin.
  void Function(String path)? onFolder;

  /// The same, with words for the box there.
  void Function(String path, Filled words)? onFilled;

  /// What waits for a person, in all sessions, the longest first.
  List<Waits> needs = const [];

  /// [needs] is what the host says now, and not what one said that has gone.
  bool needsKnown = false;
  bool _asksNeeds = false, _needsAgain = false;

  Future<void> loadNeeds() async {
    if (_asksNeeds) {
      _needsAgain = true;
      return;
    }
    _asksNeeds = true;
    try {
      do {
        _needsAgain = false;
        final r = await _live.call('host.waiting');
        if (_disposed) return;
        needs = [for (final j in r! as List<Object?>) Waits.decode(j! as Json)];
        needsKnown = true;
        notifyListeners();
        // What a schedule has begun asks before anybody has heard of its session.
        if (needs.any((w) => !sessions.any((s) => s.id == w.session))) {
          unawaited(refresh().catchError((_) {}));
        } else if (schedules.isNotEmpty) {
          unawaited(loadSchedules().catchError((_) {}));
        }
      } while (_needsAgain);
    } on Object {
      // It is asked for again with the next connection, or the next change.
    } finally {
      _asksNeeds = false;
    }
  }

  /// How much of each account's plan is used, as far as its program has said.
  List<AccountLimits> plans = const [];
  bool _asksPlans = false, _plansAgain = false;

  Future<void> loadPlans() async {
    if (_asksPlans) {
      _plansAgain = true;
      return;
    }
    _asksPlans = true;
    try {
      do {
        _plansAgain = false;
        final r = await _live.call('account.limits');
        if (_disposed) return;
        plans = [for (final j in r! as List<Object?>) AccountLimits.decode(j! as Json)];
        notifyListeners();
      } while (_plansAgain);
    } on Object {
      // It is asked for again with the next connection, or the next change.
    } finally {
      _asksPlans = false;
    }
  }

  /// The windows of one account; of the program's own sign-in, without [connection].
  List<PlanWindow> planOf(String harness, String? connection) =>
      plans.where((a) => a.harness == harness && a.connection == connection).firstOrNull?.windows ??
      const [];

  final _seen = <(String, String, int)>{};

  /// Its person has what an agent came to before them.
  void seen(String session, String agent) {
    // Said again when the host answers once more.
    final link = _link;
    if (link == null) return;
    final kept = _kept[session] ?? -1;
    for (final w in needs) {
      if (w.session != session || w.agent != agent || w.open) continue;
      if (w.at <= kept) continue;
      // Said once; the host says when it is gone.
      if (!_seen.add((session, agent, w.at))) continue;
      unawaited(
        link
            .call('agent.seen', {'session': session, 'agent': agent})
            .then((_) {}, onError: (Object _) => _seen.remove((session, agent, w.at))),
      );
    }
    if (_seen.length > 1000) _seen.clear();
  }

  /// Sessions whose person wants to be told of them again, and since when: what had ended by then is
  /// not what they have seen, though it is before them, until they have been elsewhere.
  final _kept = <String, int>{};

  /// What came of a session last waits for its person again.
  Future<void> unseen(String session) async {
    _kept[session] = DateTime.now().millisecondsSinceEpoch;
    try {
      await _live.call('agent.unseen', {'session': session});
    } on Object {
      _kept.remove(session);
      rethrow;
    }
    // It has the time it had, and is to be said once more.
    _seen.removeWhere((s) => s.$1 == session);
    if (current?.id != session) _kept.remove(session);
  }

  /// Ways to reach providers, as the host has them.
  List<Connection> connections = const [];
  final _models = <String, List<ModelInfo>>{};

  Future<void> loadConnections() async {
    final r = await _live.call('connection.list');
    connections = [for (final j in r! as List<Object?>) Connection.decode(j! as Json)];
    notifyListeners();
  }

  /// Folders as their person has named and set them up.
  List<FolderInfo> folders = const [];

  Future<void> loadFolders() async {
    final r = await _live.call('folder.list');
    folders = [for (final j in r! as List<Object?>) FolderInfo.decode(j! as Json)];
    notifyListeners();
  }

  /// What is kept of the folder at [path], as long as it is that folder still.
  FolderInfo? folderAt(String path) => folders.where((f) => f.path == path && !f.moved).firstOrNull;

  /// Says all that is kept of a folder.
  Future<void> setFolder(FolderInfo f) async {
    await _live.call('folder.set', f.encode());
    await loadFolders();
  }

  Future<void> forgetFolder(String id) async {
    await _live.call('folder.remove', {'id': id});
    await loadFolders();
  }

  /// What the host starts at a time (decision 0027), as they were made.
  List<ScheduleInfo> schedules = const [];

  Future<void> loadSchedules() async {
    final r = await _live.call('schedule.list');
    if (_disposed) return;
    schedules = [for (final j in r! as List<Object?>) ScheduleInfo.decode(j! as Json)];
    notifyListeners();
  }

  /// Says all of a schedule; without [id], adds one.
  Future<void> setSchedule(Schedule what, {String? id, bool on = true}) async {
    await _live.call('schedule.set', {'id': ?id, ...what.encode(), 'on': on});
    await loadSchedules();
  }

  Future<void> turnSchedule(String id, bool on) async {
    await _live.call('schedule.turn', {'id': id, 'on': on});
    await loadSchedules();
  }

  /// Starts it now. The session it began.
  Future<String> runSchedule(String id) async {
    // What works in a copy has that made first.
    final r = await _live.call('schedule.run', {'id': id}, _long);
    await refresh().catchError((Object _) {});
    return (r! as Json)['session']! as String;
  }

  Future<void> removeSchedule(String id) async {
    await _live.call('schedule.remove', {'id': id});
    await loadSchedules();
  }

  /// What a program of the person's own has of earlier conversations of a folder (decision 0026). Its
  /// files are read for it: only when its person says so.
  Future<Looked> earlier(String folder, String program, {String? account}) async => Looked.decode(
    (await _live.call('import.look', {
          'folder': folder,
          'program': program,
          'account': ?account,
        }, _long))!
        as Json,
  );

  /// Brings [ids] of them in, each as a session of the folder.
  Future<List<Brought>> bring(
    String folder,
    String program,
    List<String> ids, {
    required Access access,
    String? account,
    bool trust = false,
  }) async {
    final out = <Brought>[];
    // As many at a time as the host takes.
    for (var i = 0; i < ids.length; i += 20) {
      try {
        final r = await _live.call('import.bring', {
          'folder': folder,
          'program': program,
          'account': ?account,
          'ids': ids.sublist(i, (i + 20).clamp(0, ids.length)),
          'access': access.name,
          'trust': trust,
        }, _long);
        out.addAll([for (final j in r! as List<Object?>) Brought.decode(j! as Json)]);
      } on Object catch (e) {
        if (out.isEmpty) rethrow;
        // Those that came are here all the same, and it is said why the others are not.
        final why = e is Failed || e is LinkClosed ? '$e' : 'the host did not answer';
        out.addAll([for (final id in ids.skip(i)) Brought(id, why: why)]);
        break;
      }
    }
    // They are here: a list that fails to come does not change that.
    await refresh().catchError((Object _) {});
    return out;
  }

  /// How the program's own file of a session that was brought in stands; null once it goes on here.
  Future<Original?> original(String session) async {
    final r = await _live.call('import.original', {'session': session});
    return r == null ? null : Original.decode(r as Json);
  }

  /// What the host can run agents with beside itself; found without running any of it.
  List<HarnessInfo> harnesses = const [];

  Future<void> loadHarnesses() async {
    final r = await _live.call('harness.list');
    harnesses = [for (final j in r! as List<Object?>) HarnessInfo.decode(j! as Json)];
    notifyListeners();
  }

  /// From now on [id] runs the models of accounts (decision 0023).
  Future<void> chooseHarness(String id) async {
    await _live.call('harness.choose', {'harness': id});
    await loadHarnesses();
  }

  /// The model that writes short texts; none until its person chooses one (decision 0023).
  TextsModel? texts;

  Future<void> loadTexts() async {
    final r = await _live.call('texts.chosen');
    texts = r == null ? null : TextsModel.decode(r as Json);
    notifyListeners();
  }

  Future<void> chooseTexts(String connection, String model) async {
    final r = await _live.call('texts.choose', {'connection': connection, 'model': model});
    texts = r == null ? null : TextsModel.decode(r as Json);
    notifyListeners();
  }

  Future<void> textsOff() async {
    await _live.call('texts.off');
    texts = null;
    notifyListeners();
  }

  /// A commit message for the files a person chose, each as they saw it (W-43). Commits nothing.
  Future<Suggested> suggest(
    String session,
    List<(String, String?)> files, {
    String? repository,
  }) async => Suggested.decode(
    (await _live.call('git.message', {
          'session': session,
          'repository': ?repository,
          'files': [
            for (final (path, digest) in files) {'path': path, 'digest': ?digest},
          ],
        }, _long))!
        as Json,
  );

  /// What has been said of how programs are started.
  List<ProgramInfo> programs = const [];

  Future<void> loadPrograms() async {
    final r = await _live.call('program.list');
    programs = [for (final j in r! as List<Object?>) ProgramInfo.decode(j! as Json)];
    notifyListeners();
  }

  /// Says how a program is started; without [harness], adds one. Secrets go to the host and are not
  /// kept here.
  Future<String> setProgram({
    required List<String> args,
    required List<VarSet> vars,
    String? harness,
    String? account,
    String? name,
    String? path,
  }) async {
    final r = await _live.call('program.set', {
      'harness': ?harness,
      'account': ?account,
      'name': ?name,
      'path': ?path,
      'args': args,
      'vars': [for (final v in vars) v.encode()],
    });
    await loadPrograms();
    await loadHarnesses();
    return (r! as Json)['harness']! as String;
  }

  /// Takes away one its person added, or what was said of another.
  Future<void> removeProgram(String harness, {String? account}) async {
    await _live.call('program.remove', {'harness': harness, 'account': ?account});
    await loadPrograms();
    await loadHarnesses();
  }

  /// What has been changed in a session's folder.
  Future<Changes> changes(
    String session, {
    String? repository,
    String? against,
    bool base = false,
  }) async => Changes.decode(
    (await _live.call('workspace.changes', {
          'session': session,
          'repository': ?repository,
          'against': ?against,
          if (base) 'base': true,
        }, _long))!
        as Json,
  );

  Future<List<CommitInfo>> gitLog(
    String session, {
    String? repository,
    String? from,
    int most = 30,
  }) async => [
    for (final j
        in (await _live.call('git.log', {
              'session': session,
              'repository': ?repository,
              'from': ?from,
              'most': most,
            }, _long))!
            as List<Object?>)
      CommitInfo.decode(j! as Json),
  ];

  Future<CommitShown> gitShow(String session, String commit, {String? repository}) async =>
      CommitShown.decode(
        (await _live.call('git.show', {
              'session': session,
              'repository': ?repository,
              'commit': commit,
            }, _long))!
            as Json,
      );

  /// Its own first, then the remotes', each the latest first.
  Future<List<Branch>> gitBranches(String session, {String? repository}) async => [
    for (final b
        in (await _live.call('git.branches', {
              'session': session,
              'repository': ?repository,
            }, _long))!
            as List<Object?>)
      Branch.decode(b! as Json),
  ];

  /// Has [branch] out, a remote's by its whole name, or a new one with [create], from what is out
  /// or from [from]. Nothing that is not committed is lost by it.
  Future<Switched> switchBranch(
    String session,
    String branch, {
    String? repository,
    bool create = false,
    String? from,
  }) async => Switched.decode(
    (await _live.call('git.switch', {
          'session': session,
          'repository': ?repository,
          'branch': branch,
          if (create) 'create': true,
          'from': ?from,
        }, _long))!
        as Json,
  );

  /// Asks the remote what it has. Nothing of the folder changes.
  Future<String> fetch(String session, {String? repository}) async =>
      ((await _live.call('git.fetch', {'session': session, 'repository': ?repository}, _long))!
              as Json)['said']!
          as String;

  /// Commits the files as they were shown: each with the digest of what was seen, none if removed.
  Future<Committed> commit(
    String session,
    List<(String, String?)> files,
    String message, {
    String? repository,
    String? branch,
    bool ontoDefault = false,
    (String, String)? author,
  }) async => Committed.decode(
    (await _live.call('git.commit', {
          'session': session,
          'repository': ?repository,
          'files': [
            for (final (path, digest) in files) {'path': path, 'digest': ?digest},
          ],
          'message': message,
          'branch': ?branch,
          if (ontoDefault) 'onto_default': true,
          if (author case (final n, final e)) 'author': {'name': n, 'email': e},
        }, _long))!
        as Json,
  );

  Future<String> push(String session, {String? repository}) async =>
      ((await _live.call('git.push', {'session': session, 'repository': ?repository}, _long))!
              as Json)['said']!
          as String;

  Future<String> pull(String session, {String? repository}) async =>
      ((await _live.call('git.pull', {'session': session, 'repository': ?repository}, _long))!
              as Json)['said']!
          as String;

  /// What GitHub has of the pull request of the branch that is out. Asked for when a person presses.
  Future<PullLook> lookAtPull(String session, {String? repository}) async => PullLook.decode(
    (await _live.call('pull.look', {'session': session, 'repository': ?repository}, _long))!
        as Json,
  );

  Future<PullOpened> openPull(
    String session, {
    required String title,
    required String body,
    required String base,
    String? repository,
    bool draft = false,
  }) async => PullOpened.decode(
    (await _live.call('pull.open', {
          'session': session,
          'repository': ?repository,
          'title': title,
          'body': body,
          'base': base,
          if (draft) 'draft': true,
        }, _long))!
        as Json,
  );

  /// Much is read for it, and perhaps written.
  static const _long = Duration(minutes: 5);

  Map<String, Object> _in(String session, String? agent, [Map<String, Object> more = const {}]) => {
    'session': session,
    'agent': ?agent,
    ...more,
  };

  /// A file of a session's folder, or of an agent's copy of it.
  Future<FileText> readFile(String session, String path, {String? agent}) async => FileText.decode(
    (await _live.call('file.read', _in(session, agent, {'path': path}), _long))! as Json,
  );

  /// What a folder of it holds.
  Future<FileList> listFiles(String session, String path, {String? agent}) async => FileList.decode(
    (await _live.call('file.list', _in(session, agent, {'path': path}), _long))! as Json,
  );

  /// Paths that fit what is typed, the best first.
  Future<List<String>> findFiles(String session, String words, {String? agent}) async => [
    for (final p
        in (await _live.call('file.find', _in(session, agent, {'words': words}), _long))!
            as List<Object?>)
      p! as String,
  ];

  /// Lines of its files that hold what is looked for.
  Future<FoundLines> searchFiles(
    String session,
    String words, {
    String? agent,
    bool matchCase = false,
    bool word = false,
    bool regex = false,
  }) async => FoundLines.decode(
    (await _live.call(
          'file.search',
          _in(session, agent, {
            'words': words,
            if (matchCase) 'case': true,
            if (word) 'word': true,
            if (regex) 'regex': true,
          }),
          _long,
        ))!
        as Json,
  );

  /// Opens a file in the person's editor, at a line.
  Future<void> openFile(String session, String path, {String? agent, int? line, String? editor}) =>
      _live.call(
        'file.open',
        _in(session, agent, {'path': path, 'line': ?line, 'editor': ?editor}),
        _long,
      );

  /// Shows a file in the system's file manager.
  Future<void> showFile(String session, String path, {String? agent}) =>
      _live.call('file.show', _in(session, agent, {'path': path}), _long);

  /// Opens [url] in the person's browser, once they were shown all of it and said so. The host, not
  /// the window, starts it (SI-14), and refuses what is no address of the web.
  Future<void> openLink(String session, String url) =>
      _live.call('link.open', {'session': session, 'url': url}, _long);

  /// The person's editors that were found.
  Future<List<EditorInfo>> editors() async => [
    for (final e in (await _live.call('editor.list', {}, _long))! as List<Object?>)
      EditorInfo.decode(e! as Json),
  ];

  /// Opens a terminal of the person's own in a session's folder; [command] is typed into it.
  Future<String> openTerminal(String session, int cols, int rows, {String? command}) async {
    final r = await _live.call('terminal.open', {
      'session': session,
      'cols': cols,
      'rows': rows,
      'command': ?command,
    }, _long);
    return (r! as Json)['terminal']! as String;
  }

  /// The browsers agents have open (decision 0021).
  Future<List<BrowserInfo>> browsers() async => [
    for (final j in (await _live.call('browser.list'))! as List<Object?>)
      BrowserInfo.decode(j! as Json),
  ];

  /// Opens what an agent's job serves at [port] in that agent's browser.
  Future<void> openBrowser(String session, String agent, int port) =>
      _live.call('browser.open', {'session': session, 'agent': agent, 'port': port}, _long);

  /// Its view, once it is past [seen], or after a while as it is.
  Future<BrowserView> browserView(String session, String agent, int seen) async =>
      BrowserView.decode(
        (await _live.call('browser.view', {
              'session': session,
              'agent': agent,
              'seen': seen,
            }, _long))!
            as Json,
      );

  Future<void> holdBrowser(String session, String agent, bool person) =>
      _live.call('browser.hold', {'session': session, 'agent': agent, 'person': person});

  /// What its person does on the page: as `browser.input` says it.
  Future<void> browserInput(String session, String agent, Json input) =>
      _live.call('browser.input', {'session': session, 'agent': agent, 'input': input});

  Future<void> sizeBrowser(String session, String agent, int width, int height, bool dark) =>
      _live.call('browser.size', {
        'session': session,
        'agent': agent,
        'width': width,
        'height': height,
        'dark': dark,
      }, _long);

  Future<Pointed> pointAt(String session, String agent, double x, double y) async => Pointed.decode(
    (await _live.call('browser.point', {
          'session': session,
          'agent': agent,
          'x': x,
          'y': y,
        }, _long))!
        as Json,
  );

  Future<void> closeBrowser(String session, String agent) =>
      _live.call('browser.close', {'session': session, 'agent': agent}, _long);

  Future<List<TerminalInfo>> terminals() async => [
    for (final j in (await _live.call('terminal.list'))! as List<Object?>)
      TerminalInfo.decode(j! as Json),
  ];

  /// Its screen, once it has changed since [seen], or after a while as it is.
  Future<Screen> screen(String terminal, int seen) async => Screen.decode(
    (await _live.call('terminal.screen', {'terminal': terminal, 'seen': seen}, _long))! as Json,
  );

  Future<void> typeInto(String terminal, String text) =>
      _live.call('terminal.input', {'terminal': terminal, 'text': text});

  Future<void> resizeTerminal(String terminal, int cols, int rows) =>
      _live.call('terminal.resize', {'terminal': terminal, 'cols': cols, 'rows': rows});

  Future<void> scrollTerminal(String terminal, int back) =>
      _live.call('terminal.scroll', {'terminal': terminal, 'back': back});

  /// While something runs in it, only with [force].
  Future<void> closeTerminal(String terminal, {bool force = false}) =>
      _live.call('terminal.close', {'terminal': terminal, if (force) 'force': true}, _long);

  /// What agents have left running, in all sessions.
  Future<List<JobInfo>> jobs() async => [
    for (final j in (await _live.call('job.list', {}))! as List<Object?>)
      JobInfo.decode(j! as Json),
  ];

  /// What an agent has changed in its own copy of the folder.
  Future<CopyChanges> copyChanges(String session, String agent) async => CopyChanges.decode(
    (await _live.call('copy.changes', {'session': session, 'agent': agent}, _long))! as Json,
  );

  /// Brings changes in, each as it was shown.
  Future<Moved> bringIn(String session, String agent, List<CopyFile> files) async => Moved.decode(
    (await _live.call('copy.bring', {
          'session': session,
          'agent': agent,
          'files': [for (final f in files) f.encode()],
        }, _long))!
        as Json,
    'brought',
  );

  /// Puts back what was there before the last that was brought in, as it was named.
  Future<Moved> putBack(String session, String agent, String back) async => Moved.decode(
    (await _live.call('copy.back', {'session': session, 'agent': agent, 'back': back}, _long))!
        as Json,
    'back',
  );

  /// Takes over what has changed in the folder: how many files, what its agent should be told of
  /// those both have changed, and what was not taken over, with why.
  Future<(int, String?, List<(String, String)>)> renewCopy(String session, String agent) async {
    final r = await _live.call('copy.renew', {'session': session, 'agent': agent}, _long);
    final j = r! as Json;
    return (j['taken']! as int, j['say'] as String?, Moved.leftOf(j));
  }

  /// Throws the copy away; [lose]: with what was changed in it.
  Future<void> removeCopy(String session, String agent, {required bool lose}) =>
      _live.call('copy.remove', {'session': session, 'agent': agent, 'lose': lose}, _long);

  /// Accounts whose models a harness runs: not those of programs.
  List<Connection> get own => [
    for (final c in connections)
      if (c.signIn == null) c,
  ];

  /// Accounts of a program, beside its first.
  List<Connection> accountsOf(String harness) {
    final p = harnesses.where((h) => h.id == harness).firstOrNull?.accounts;
    return [
      for (final c in connections)
        if (p != null && c.provider == p) c,
    ];
  }

  /// As a person knows it.
  String harnessName(String id) => id == 'axiom'
      ? 'Axiom\'s own, of before'
      : harnesses.where((h) => h.id == id).firstOrNull?.name ??
            (id.startsWith('p_') ? 'a program that was removed' : id);

  /// The secret goes to the host and is not kept here.
  Future<String> connect(String name, String provider, {String? url, String? secret}) async {
    final r = await _live.call('connection.add', {
      'name': name,
      'provider': provider,
      'url': ?url,
      'secret': ?secret,
    });
    // It is added: a list that fails to come must not make its person add it again.
    await loadConnections().catchError((Object _) {});
    return (r! as Json)['connection']! as String;
  }

  Future<void> disconnect(String id) async {
    await _live.call('connection.remove', {'connection': id});
    _models.remove(id);
    // The host has turned it off with its account.
    if (texts?.connection == id) texts = null;
    await loadConnections();
  }

  /// What was last heard of a connection's models; null before that.
  List<ModelInfo>? modelsOf(String connection) => _models[connection];

  /// What providers and programs have said of their models, as the host has kept it.
  List<ModelList> lists = const [];

  Future<void> loadLists() async {
    final r = await _live.call('model.known');
    lists = [for (final j in r! as List<Object?>) ModelList.decode(j! as Json)];
    notifyListeners();
  }

  /// What is known of models that are in no list, by account and name.
  final _about = <(String, String), ModelInfo?>{};
  static const _mostAbout = 200;
  ModelInfo? aboutOf(String connection, String model) => _about[(connection, model)];

  /// Asks the host once what can be said to a model; it asks nobody.
  Future<void> about(String connection, String model) async {
    final key = (connection, model);
    if (model.isEmpty || _about.containsKey(key)) return;
    if (_about.length >= _mostAbout) _about.clear();
    _about[key] = null;
    final r = await _live.call('model.about', {'connection': connection, 'model': model});
    _about[key] = ModelInfo.decode(r! as Json);
    notifyListeners();
  }

  Future<List<ModelInfo>> models(String connection) async {
    final r = await _live.call('model.list', {'connection': connection});
    final all = [for (final j in r! as List<Object?>) ModelInfo.decode(j! as Json)];
    _models[connection] = all;
    notifyListeners();
    unawaited(loadLists().catchError((Object _) {}));
    return all;
  }

  /// What was allowed in a session, the last first, as the host has it on record (SI-23).
  Future<List<Deed>> allowed(String session, {int? before, int most = 50}) async => [
    for (final j
        in (await _live.call('audit.read', {'session': session, 'before': ?before, 'limit': most}))!
            as List<Object?>)
      Deed.decode(j! as Json),
  ];

  /// What the host keeps everything to.
  Future<List<HostLimit>> limits() async {
    final r = await _live.call('host.limits');
    return [for (final j in r! as List<Object?>) HostLimit.decode(j! as Json)];
  }

  Future<String> addAgent(
    String session,
    String name,
    Execution x,
    Access access, {
    bool trust = false,
    bool apart = false,
  }) async {
    final r = await _live.call('agent.add', {
      if (apart) 'apart': true,
      'session': session,
      'name': name,
      'execution': x.encode(),
      'access': access.name,
      'trust': trust,
    });
    return (r! as Json)['agent']! as String;
  }

  Future<void> setAgent(String session, String agent, {Execution? execution, Access? access}) =>
      _live.call('agent.set', {
        'session': session,
        'agent': agent,
        'execution': ?execution?.encode(),
        'access': ?access?.name,
      });

  /// [key] names what is said: again under the same name, it is heard once.
  /// [after]: when the turn that is on is over, and not as soon as it can hear it.
  Future<void> prompt(
    String session,
    String agent,
    String text, {
    String? key,
    bool after = false,
  }) => _live.call('agent.prompt', {
    'session': session,
    'agent': agent,
    'text': text,
    'key': ?key,
    if (after) 'when': 'after',
    // A copy of the folder may have to be made first.
  }, _long);

  /// Sends something up, to go with what is said ([promptWith]). [read] gives its next bytes, at most
  /// so many. [wanted]: asked before each part; with a no it is given up, and nothing of it stays.
  Future<Attached?> attach(
    String name,
    int bytes,
    Future<Uint8List> Function(int most) read, {
    required bool Function() wanted,
  }) async {
    final link = _live;
    final r = await link.call('attach.begin', {'name': name, 'bytes': bytes});
    final id = (r! as Json)['attachment']! as String;
    try {
      for (var at = 0; at < bytes;) {
        final b = await read(min(Attached.part, bytes - at));
        if (b.isEmpty) throw const Failed(0, 'bad_request', 'It changed while it was read.');
        if (!wanted()) {
          unawaited(unattach(id));
          return null;
        }
        await link.call('attach.part', {'attachment': id, 'at': at, 'data': base64Encode(b)});
        at += b.length;
      }
      return Attached.decode((await link.call('attach.end', {'attachment': id}))! as Json);
    } on Object {
      unawaited(unattach(id));
      rethrow;
    }
  }

  /// It is not to be said after all. If nobody hears this, the host forgets it by itself.
  Future<void> unattach(String id) async {
    try {
      await _live.call('attach.drop', {'attachment': id});
    } on Object {
      return;
    }
  }

  /// The bytes of what was attached, to be shown.
  Future<Uint8List> attached(String id) async {
    final all = BytesBuilder(copy: false);
    while (true) {
      final r = await _live.call('attach.read', {'attachment': id, 'at': all.length}) as Json;
      all.add(base64Decode(r['data']! as String));
      if (r['end'] == true) return all.takeBytes();
    }
  }

  /// As [prompt], with what was sent up before, by name; then the words may be none.
  Future<void> promptWith(
    String session,
    String agent,
    String text,
    List<String> attached, {
    String? key,
    bool after = false,
  }) => _live.call('agent.prompt', {
    'session': session,
    'agent': agent,
    'text': text,
    'key': ?key,
    if (after) 'when': 'after',
    'with': attached,
  }, _long);

  /// Takes back what waits to be heard: the words. Fails if the agent has heard them.
  Future<String> takeBack(String session, String agent, String item) async {
    final r = await _live.call('prompt.take', {'session': session, 'agent': agent, 'item': item});
    return (r! as Json)['text']! as String;
  }

  /// Has it heard as soon as it can be; by an agent that is not at work, at once.
  Future<void> sayNow(String session, String agent, String item) =>
      _live.call('prompt.now', {'session': session, 'agent': agent, 'item': item}, _long);

  Future<Report> report() async =>
      Report.decode((await _live.call('host.report', const {}, _long))! as Json);

  /// What was used from [from] on and before [to], and what it cost; [offset] is how far from UTC a
  /// day begins for who asks.
  Future<UsedSum> used(DateTime from, DateTime to, UsedBy by, Duration offset) async =>
      UsedSum.decode(
        (await _live.call('usage.sum', {
              'from': from.millisecondsSinceEpoch,
              'to': to.millisecondsSinceEpoch,
              'by': by.name,
              'offset_minutes': offset.inMinutes,
            }))!
            as Json,
      );

  Future<Awake> awake() async => Awake.decode((await _live.call('awake.look'))! as Json);
  Future<Awake> stayAwake(StayAwake v) async =>
      Awake.decode((await _live.call('awake.set', {'stay': v.name}))! as Json);

  /// Has an agent go on whose run was cut short by the end of the host. [anew]: its program cannot take
  /// up what was said, and begins again with what its person said last.
  Future<Continued> goOn(
    String session,
    String agent,
    String run, {
    required String key,
    bool anew = false,
  }) async {
    final r = await _live.call('agent.continue', {
      'session': session,
      'agent': agent,
      'run': run,
      'key': key,
      if (anew) 'anew': true,
    }, _long);
    return Continued.decode(r! as Json);
  }

  /// [words]: with a no, why.
  Future<void> answer(String session, RequestOpened r, Answer a, {String? words}) =>
      _live.call('request.answer', {
        'session': session,
        'request': r.request,
        'answer': a.name,
        'digest': r.digest,
        'words': ?words,
      });

  /// To what an agent wants to know: one for each thing it asked.
  Future<void> reply(String session, QuestionOpened q, List<Pick> said) =>
      _live.call('question.answer', {
        'session': session,
        'question': q.question,
        'digest': q.digest,
        'answers': [for (final p in said) p.encode()],
      });

  Future<void> dismiss(String session, QuestionOpened q) =>
      _live.call('question.dismiss', {'session': session, 'question': q.question});

  Future<void> cancel(String session, String run) =>
      _live.call('run.cancel', {'session': session, 'run': run});

  Future<void> replay(String session, String path, {double speed = 1}) async =>
      _live.call('replay.start', {'session': session, 'path': path, 'speed': speed});

  Future<void> _follow(SessionModel m) async {
    final link = _link;
    try {
      await link?.follow(m.id, m.seq);
    } on Failed catch (e) {
      // The connection is well; this session is not.
      if (identical(m, current)) m.failed(e.message);
    } on LinkClosed catch (e) {
      // Not answered in time, on a connection that is otherwise alive.
      if (identical(m, current) && identical(link, _link) && link != null) m.failed(e.why);
    }
  }

  void _message(Message m) {
    final c = current;
    switch (m) {
      case Events(:final session, :final events):
        if (session != c?.id) return _link?.consumed(events.length);
        _pending.addAll(events);
        _schedule();
      case Resync(:final session, :final last) when session == c?.id:
        // Falling behind now and then is normal, and goes on at a slower pace each time. A history
        // that keeps changing is not, and is said.
        final now = DateTime.now();
        _restarts
          ..removeWhere((t) => now.difference(t) > const Duration(seconds: 10))
          ..add(now);
        if (last > 0) {
          _drainAll();
          Timer(Duration(milliseconds: 20 << _restarts.length.clamp(0, 6)), () {
            if (!_disposed && identical(current, c)) unawaited(_follow(c!));
          });
          return;
        }
        if (_restarts.length > 3) {
          c!.failed('the host and this window disagree about the session');
          return;
        }
        // The host has another history: begin again rather than mix the two.
        _forget();
        current = SessionModel(c!.id);
        notifyListeners();
        unawaited(_follow(current!));
      case WaitingChanged():
        unawaited(loadNeeds());
      case LimitsChanged():
        unawaited(loadPlans());
      case SessionsChanged():
        unawaited(_changed());
      case FolderOpened(:final path, :final filled):
        filled == null ? onFolder?.call(path) : onFilled?.call(path, filled);
      case Fault(:final session, words: deletedWords) when session == c?.id:
        // As the list has it: what it holds itself may not have been read yet.
        final listed = sessions.where((x) => x.id == session).firstOrNull;
        final title = listed?.title ?? c!.title, mine = _deleting.contains(session);
        _left(session);
        if (!mine) onDeleted?.call(session, title);
      case Fault(:final session, :final words) when session == c?.id:
        c!.failed(words);
      case _:
    }
  }

  void _forget() {
    _link?.consumed(_pending.length - _at);
    _pending.clear();
    _at = 0;
  }

  /// Waiting events, for the tests.
  @visibleForTesting
  int get waiting => _pending.length - _at;

  /// One batch per frame, however many messages came; on a timer while no frames are drawn.
  void _schedule() {
    if (_scheduled || _disposed) return;
    _scheduled = true;
    final b = SchedulerBinding.instance;
    if (b.framesEnabled) {
      b
        ..scheduleFrameCallback((_) => _drain())
        ..ensureVisualUpdate();
      // A window that is hidden while this waits must not hold it.
      _drainTimer = Timer(const Duration(milliseconds: 250), _drain);
    } else {
      _drainTimer = Timer(const Duration(milliseconds: 100), _drain);
    }
  }

  /// Applies everything that waits, whatever it costs: before a connection is let go.
  void _drainAll() {
    if (_at < _pending.length) current?.apply(_pending.sublist(_at));
    _forget();
  }

  static const _slice = 256, _sliceText = 64 * 1024, _budget = Duration(milliseconds: 4);

  static int _weight(Event e) => switch (e.body) {
    ItemDelta(:final text) || ItemEnded(:final text) => text.length,
    _ => 64,
  };

  void _drain() {
    if (!_scheduled || _disposed) return;
    _drainTimer?.cancel();
    _scheduled = false;
    final c = current;
    final sw = Stopwatch()..start();
    final from = _at;
    while (_at < _pending.length && sw.elapsed < _budget) {
      var to = _at, text = 0;
      while (to < _pending.length && to - _at < _slice && text < _sliceText) {
        text += _weight(_pending[to++]);
      }
      c?.apply(_pending.sublist(_at, to));
      _at = to;
    }
    _link?.consumed(_at - from);
    if (_at == _pending.length) {
      _pending.clear();
      _at = 0;
    } else {
      _schedule();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _retry?.cancel();
    _drainTimer?.cancel();
    _drop();
    super.dispose();
  }
}
