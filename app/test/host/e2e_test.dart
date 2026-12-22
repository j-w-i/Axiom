import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:axiom/host/arranged.dart';
import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/link.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/schedule.dart';
import 'package:axiom/host/session_model.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'unix_server.dart';

/// Through the real host process. `scripts/check.sh` builds it first; without it this fails.
final hostBinary = File('../engine/target/debug/axiom-host${Platform.isWindows ? '.exe' : ''}')
    .absolute
    .path;

/// The host's tests' program that plays a script, built with it.
final fakeAgent = File('../engine/target/debug/host-fake-agent${Platform.isWindows ? '.exe' : ''}')
    .absolute
    .path;

void main() {
  late Directory dir;
  late HostPaths paths;
  Process? host;

  Future<void> startHost() async {
    final p = host = await Process.start(
      hostBinary,
      const [],
      environment: {'AXIOM_DATA': paths.data},
    );
    unawaited(p.stderr.drain<void>());
    await p.stdout.first;
  }

  Future<HostLink> link() async => HostLink.connect(
    endpoint: File(paths.endpointFile).readAsStringSync(),
    token: File(paths.token).readAsStringSync(),
  );

  setUp(() async {
    expect(File(hostBinary).existsSync(), isTrue, reason: 'cargo build -p axiom-host first');
    dir = Directory.systemTemp.createTempSync('ax');
    paths = HostPaths('${dir.path}/d');
    await startHost();
  });
  tearDown(() async {
    host?.kill(ProcessSignal.sigkill);
    await host?.exitCode;
    // A host that was asked to stop may hold its files for a moment (Windows).
    for (var n = 0; ; n++) {
      try {
        dir.deleteSync(recursive: true);
        break;
      } on FileSystemException {
        if (n == 50) rethrow;
        await Future<void>.delayed(const Duration(milliseconds: 100));
      }
    }
  });

  String script(int words, {int after = 0}) {
    final f = File('${dir.path}/s$words.jsonl')
      ..writeAsStringSync(
        [
          '{"do":"agent","name":"Lead","model":"m"}',
          '{"do":"start","item":"p","kind":"prose"}',
          for (var i = 0; i < words; i++)
            '{"after":$after,"do":"text","item":"p","text":"w$i${i % 20 == 19 ? r'\n\n' : ' '}"}',
          '{"do":"end","item":"p","outcome":"completed"}',
          '{"do":"finish","outcome":"completed"}',
        ].join('\n'),
      );
    return f.path;
  }

  test('a replay streams from the host to the model', () async {
    final l = await link();
    final id = ((await l.call('session.create', {'title': 'S'}))! as Json)['session']! as String;
    final m = SessionModel(id);
    final done = Completer<void>();
    l.messages.listen((x) {
      if (x case Events(:final events)) {
        m.apply(events);
        if (events.any((e) => e.body is RunEnded)) done.complete();
      }
    });
    await l.call('session.follow', {'session': id});
    await l.call('replay.start', {'session': id, 'path': script(2000), 'speed': 1.0});
    await done.future.timeout(const Duration(seconds: 10));
    final a = m.agents.values.single;
    expect([a.name, a.execution.harness, a.execution.model], ['Lead', 'replay', 'm']);
    final blocks = a.items.single.doc.closed;
    expect(blocks.length, 100);
    expect(blocks.expand((b) => b.text.split(' ')), [for (var i = 0; i < 2000; i++) 'w$i']);
    l.close();
  });

  test('what a run used is asked for, and what nobody said is not nothing', () async {
    final s = HostStore(paths: paths, binary: null, spawn: false);
    await s.start();
    final now = DateTime.now();
    final to = now.add(const Duration(days: 1)), from = now.subtract(const Duration(days: 1));
    Future<UsedSum> used(UsedBy by) => s.used(from, to, by, now.timeZoneOffset);
    expect((await used(UsedBy.day)).rows, isEmpty);
    final l = await link();
    final id = ((await l.call('session.create', {'title': 'S'}))! as Json)['session']! as String;
    await l.call('replay.start', {'session': id, 'path': script(3), 'speed': 1.0});
    var sum = await used(UsedBy.session);
    for (var n = 0; sum.all.runs == 0 && n < 100; n++) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
      sum = await used(UsedBy.session);
    }
    final r = sum.rows.single;
    expect((r.key, r.name, r.tokens, r.runs, r.untold, r.unpriced), (id, 'S', null, 1, 1, 1));
    l.close();
    s.dispose();
  });

  test('the host tells what it keeps everything to', () async {
    final s = HostStore(paths: paths, binary: null, spawn: false);
    await s.start();
    final all = await s.limits();
    expect(all.length, greaterThan(15));
    expect(all.firstWhere((l) => l.what == 'Agents in a session').most, greaterThan(1));
    expect(all.any((l) => l.unit == LimitUnit.unknown), isFalse);
    s.dispose();
  });

  test('what is attached goes up in parts and is read back as it was', () async {
    final s = HostStore(paths: paths, binary: null, spawn: false);
    addTearDown(s.dispose);
    await s.start();
    final bytes = Uint8List.fromList([for (var i = 0; i < Attached.part * 2 + 5; i++) 65 + i % 7]);
    var at = 0;
    Future<Uint8List> read(int n) async {
      final b = Uint8List.sublistView(bytes, at, at + n);
      at += n;
      return b;
    }

    final a = (await s.attach('/x/a log.txt', bytes.length, read, wanted: () => true))!;
    expect((a.name, a.kind, a.bytes), ('a log.txt', AttachedKind.text, bytes.length));
    expect(await s.attached(a.id), bytes);
    await s.unattach(a.id);
    await expectLater(
      s.attached(a.id),
      throwsA(isA<Failed>().having((e) => e.code, 'code', 'not_found')),
    );
    // Not wanted any more while it goes up: nothing of it stays.
    at = 0;
    expect(await s.attach('b', bytes.length, read, wanted: () => at < Attached.part * 2), isNull);
    final kept = Directory('${paths.data}/attachments');
    for (var n = 0; kept.listSync().isNotEmpty; n++) {
      expect(n, lessThan(100), reason: 'it stays');
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
    await expectLater(
      s.attach('id_rsa', 5, read, wanted: () => true),
      throwsA(isA<Failed>().having((e) => e.message, 'words', contains('looks like a key'))),
    );
  });

  test('a schedule is kept by the host, and what it starts waits for its person', () async {
    final s = HostStore(paths: paths, binary: null, spawn: false);
    addTearDown(s.dispose);
    await s.start();
    // A program of the person's own, which is never let start here.
    final mine = Directory('${dir.path}/mine')..createSync();
    final work = Directory('${dir.path}/w')..createSync();
    final program = '${mine.path}/agent-x${Platform.isWindows ? '.exe' : ''}';
    File(fakeAgent).copySync(program);
    final harness = await s.setProgram(args: const [], vars: const [], name: 'X', path: program);
    Schedule what({bool trust = true, When when = const EveryMinutes(60)}) => Schedule(
      name: 'Review',
      workspace: work.path,
      execution: Execution(harness: harness),
      access: Access.ask,
      trust: trust,
      text: 'Look.',
      when: when,
    );
    for (final wrong in [
      what(trust: false),
      what(when: const EveryMinutes(1)),
      what(when: const OnceAt('2020-01-01', 0)),
    ]) {
      await expectLater(s.setSchedule(wrong), throwsA(isA<Failed>()));
    }
    await s.setSchedule(what());
    var k = s.schedules.single;
    expect([k.on, k.what.name, (k.what.when as EveryMinutes).minutes], [true, 'Review', 60]);
    expect(k.next, greaterThan(DateTime.now().millisecondsSinceEpoch));
    // A day of the week and a minute, as they were said.
    await s.setSchedule(what(when: const OnDays(540, [7])), id: k.id);
    final next = DateTime.fromMillisecondsSinceEpoch(s.schedules.single.next!);
    expect([next.weekday, next.hour, next.minute], [DateTime.sunday, 9, 0]);
    await s.turnSchedule(k.id, false);
    expect([s.schedules.single.on, s.schedules.single.next], [false, null]);
    final session = await s.runSchedule(k.id);
    for (var i = 0; i < 500 && !s.needs.any((w) => w.session == session); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
    expect(s.needs.single.need, Need.asks);
    expect(s.sessions.single.id, session);
    await s.loadSchedules();
    k = s.schedules.single;
    expect([k.past.single.came, k.past.single.session], [Came.started, session]);
    await s.removeSchedule(k.id);
    expect(s.schedules, isEmpty);
  });

  test('an agent is told to go on as the host understands it', () async {
    final s = HostStore(paths: paths, binary: null, spawn: false);
    await s.start();
    final id = await s.create('S', workspace: dir.path);
    // There is no such agent: it was understood.
    await expectLater(
      s.goOn(id, 'a_none', 'r', key: 'k', anew: true),
      throwsA(isA<Failed>().having((f) => f.message, 'message', contains('no such agent'))),
    );
    for (var i = 0; i < 100 && !s.needsKnown; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
    expect((s.needsKnown, s.needs.length), (true, 0));
    expect((await s.awake()).stay, StayAwake.never);
    expect((await s.stayAwake(StayAwake.plugged)).stay, StayAwake.plugged);
    expect((await s.stayAwake(StayAwake.never)).held, Held.no);
    s.dispose();
  });

  test('a wrong token and a missing host are errors with words', () async {
    await expectLater(
      HostLink.connect(endpoint: File(paths.endpointFile).readAsStringSync(), token: 'no'),
      throwsA(isA<Failed>().having((f) => f.code, 'code', 'unauthorised')),
    );
    await expectLater(
      HostLink.connect(endpoint: '${dir.path}/nothing.sock', token: 'x'),
      throwsA(isA<LinkClosed>()),
    );
    final l = await link();
    await expectLater(l.call('no.such'), throwsA(isA<Failed>()));
    expect(((await l.call('host.status'))! as Json)['pid'], host!.pid);
    l.close();
  });

  test('closing closes the socket at once, and leaves nothing behind', () async {
    final watch = await link();
    Future<int> clients() async => ((await watch.call('host.status'))! as Json)['clients']! as int;
    for (var i = 0; i < 12; i++) {
      (await link()).close();
    }
    var n = 99;
    for (var i = 0; i < 100 && n > 1; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 30));
      n = await clients();
    }
    expect(n, 1);
    watch.close();
  });

  test('a host that does not answer is given up on', () async {
    final silent = await UnixServer.bind('${dir.path}/silent.sock');
    final sw = Stopwatch()..start();
    await expectLater(
      HostLink.connect(
        endpoint: '${dir.path}/silent.sock',
        token: 'x',
        timeout: const Duration(milliseconds: 300),
      ),
      throwsA(isA<LinkClosed>()),
    );
    expect(sw.elapsedMilliseconds, lessThan(3000));
    await silent.close();
  });

  test('a follow that replaces another gets nothing of the first', () async {
    final l = await link();
    Future<String> made(int words) async {
      final id = ((await l.call('session.create', {'title': 'S'}))! as Json)['session']! as String;
      for (var k = 0; k < 4; k++) {
        await l.call('replay.start', {'session': id, 'path': script(words + k), 'speed': 0.0});
      }
      return id;
    }

    final a = await made(3000), b = await made(10);
    await Future<void>.delayed(const Duration(milliseconds: 600));
    final got = <Event>[];
    l.messages.listen((m) {
      if (m is Events && m.session == a) got.addAll(m.events);
    });
    for (var round = 0; round < 12; round++) {
      unawaited(l.follow(a, 0));
      await Future<void>.delayed(Duration(milliseconds: round));
      unawaited(l.unfollow(a));
      unawaited(l.follow(b, 0));
    }
    got.clear();
    await l.follow(a, 0);
    got.clear(); // only what comes after the answer counts
    await l.unfollow(a);
    got.clear();
    await l.follow(a, 0);
    final from = got.length;
    await Future<void>.delayed(const Duration(milliseconds: 600));
    final seqs = [for (final e in got.skip(from)) e.seq];
    expect(seqs, isNotEmpty);
    expect(seqs.first, 1);
    for (var i = 1; i < seqs.length; i++) {
      expect(seqs[i], greaterThan(seqs[i - 1]));
    }
    l.close();
  });

  testWidgets('what one window does with a session, another sees and can prevent the undoing of', (
    t,
  ) async {
    await t.runAsync(() async {
      final one = HostStore(paths: paths, binary: null, spawn: false);
      final two = HostStore(paths: paths, binary: null, spawn: false);
      await one.start();
      await two.start();
      SessionInfo of(HostStore s, String id) => s.sessions.firstWhere((x) => x.id == id);
      Future<void> until(bool Function() f) async {
        for (var i = 0; i < 250 && !f(); i++) {
          await Future<void>.delayed(const Duration(milliseconds: 20));
        }
        expect(f(), isTrue);
      }

      final a = await one.create('make the parser faster'), b = await one.create('B');
      // Long before it would have asked by itself.
      await until(() => two.sessions.length == 2);
      await one.open(a);
      await two.rename(a, 'Faster parser');
      await until(
        () => of(one, a).title == 'Faster parser' && one.current!.title == 'Faster parser',
      );
      expect(of(one, a).arranged.named, isTrue);
      await one.arrange([a, b], Arrange.pin);
      await one.arrange([b], Arrange.place(null));
      await until(() => of(two, b).arranged.place.isNotEmpty);
      await until(() => of(two, b).arranged.place.compareTo(of(two, a).arranged.place) < 0);
      final before = await one.arrange([a], Arrange.aside);
      await one.arrange(const [], Arrange.restore(before));
      expect([of(one, a).arranged.away, of(one, a).arranged.pinned], [false, true]);
      final again = await one.arrange([a], Arrange.snooze(null));
      await two.arrange([a], Arrange.wake);
      await expectLater(
        one.arrange(const [], Arrange.restore(again)),
        throwsA(isA<Failed>().having((f) => f.message, 'message', contains('since'))),
      );
      await one.rename(a, '');
      expect(of(one, a).title, 'make the parser faster');
      await expectLater(one.unseen(b), throwsA(isA<Failed>()));
      one.dispose();
      two.dispose();
    });
  });

  testWidgets('a session is found by its name, and deleted for every window', (t) async {
    await t.runAsync(() async {
      final one = HostStore(paths: paths, binary: null, spawn: false);
      final two = HostStore(paths: paths, binary: null, spawn: false);
      await one.start();
      await two.start();
      final gone = <(String, String)>[];
      for (final s in [one, two]) {
        s.onDeleted = (id, title) => gone.add((id, title));
      }
      final a = await one.create('The lamp'), b = await one.create('B');
      final found = await two.search('lamp');
      expect([for (final h in found.hits) (h.session, h.title, h.said)], [(a, 'The lamp', null)]);
      await one.open(a);
      await two.open(a);
      // Whoever has an older name of it means another.
      await two.rename(a, 'Lamp');
      await expectLater(one.delete(a, 'The lamp'), throwsA(isA<Failed>()));
      expect((await one.delete(a, 'Lamp')).gone, isTrue);
      for (var i = 0; i < 250 && (two.current != null || two.sessions.length != 1); i++) {
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
      expect([one.current, two.current], [null, null]);
      for (final s in [one, two]) {
        expect([for (final x in s.sessions) x.id], [b]);
      }
      expect(gone, [(a, 'Lamp')], reason: 'who did it knows');
      expect((await two.search('lamp')).hits, isEmpty);
      one.dispose();
      two.dispose();
    });
  });

  testWidgets('switching away and back loses nothing', (t) async {
    await t.runAsync(() async {
      final l = await link();
      Future<String> made(int runs) async {
        final id =
            ((await l.call('session.create', {'title': 'S'}))! as Json)['session']! as String;
        for (var k = 0; k < runs; k++) {
          await l.call('replay.start', {'session': id, 'path': script(2000), 'speed': 0.0});
        }
        return id;
      }

      final a = await made(6), b = await made(1);
      await Future<void>.delayed(const Duration(milliseconds: 800));
      final store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      await store.start();
      Future<void> frames(int ms) async {
        final end = DateTime.now().add(Duration(milliseconds: ms));
        while (DateTime.now().isBefore(end)) {
          await Future<void>.delayed(const Duration(milliseconds: 5));
          await t.pump();
        }
      }

      for (final wait in [0, 5, 25, 60, 120]) {
        await store.open(a);
        await frames(wait);
        await store.open(b);
        await frames(3);
        await store.open(a);
        await frames(900);
        final m = store.current!;
        expect([m.id, m.unknown, m.agents.length], [a, 0, 6], reason: 'after $wait ms');
      }
      store.dispose();
      l.close();
    });
  });

  testWidgets('a session that cannot be followed is its own problem, not the host\'s', (t) async {
    await t.runAsync(() async {
      final store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      await store.start();
      await store.open('s_gone');
      expect(store.phase, HostPhase.connected);
      expect(store.current!.fault, isNotNull);
      await Future<void>.delayed(const Duration(seconds: 2));
      final l = await link();
      expect(((await l.call('host.status'))! as Json)['clients'], 2);
      store.dispose();
      l.close();
    });
  });

  testWidgets('a hidden window keeps up and holds nothing back', (t) async {
    await t.runAsync(() async {
      final store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      await store.start();
      final id = await store.create('S');
      await store.open(id);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
      expect(t.binding.framesEnabled, isFalse);
      for (var k = 0; k < 5; k++) {
        await store.replay(id, script(2000), speed: 0);
      }
      final end = DateTime.now().add(const Duration(seconds: 10));
      bool done() =>
          store.current!.agents.length == 5 &&
          store.current!.agents.values.every((a) => a.ended == Outcome.completed);
      while (!done() && DateTime.now().isBefore(end)) {
        await Future<void>.delayed(const Duration(milliseconds: 30));
      }
      expect(done(), isTrue);
      expect(store.waiting, 0);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      store.dispose();
    });
  });

  testWidgets('the store survives the host being killed, and shows how the run ended', (t) async {
    await t.runAsync(() async {
      final store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      Future<void> settle(bool Function() ok) async {
        final end = DateTime.now().add(const Duration(seconds: 15));
        while (!ok()) {
          if (DateTime.now().isAfter(end)) fail('timed out: ${store.phase} ${store.problem}');
          await Future<void>.delayed(const Duration(milliseconds: 20));
          await t.pump();
        }
      }

      unawaited(store.start());
      await settle(() => store.phase == HostPhase.connected);
      final id = await store.create('S');
      await store.open(id);
      await store.replay(id, script(50000, after: 1));
      AgentModel? agent() => store.current!.agents.values.firstOrNull;
      await settle(() => (agent()?.items.firstOrNull?.doc.closed.length ?? 0) > 3);
      final before = agent()!.items.single.doc.closed.map((b) => b.text).toList();

      host!.kill(ProcessSignal.sigkill);
      await host!.exitCode;
      await settle(() => store.phase == HostPhase.unreachable);
      await startHost();
      await settle(() => agent()!.items.single.outcome != null);

      expect(agent()!.items.single.outcome, Outcome.interrupted);
      final after = agent()!.items.single.doc.closed.map((b) => b.text).toList();
      expect(after.take(before.length), before, reason: 'nothing that was shown is lost');
      expect(store.phase, HostPhase.connected);
      expect(store.sessions.single.running, isFalse);
      store.dispose();
    });
  });

  testWidgets('the store starts a host that outlives it', (t) async {
    await t.runAsync(() async {
      host!.kill(ProcessSignal.sigkill);
      await host!.exitCode;
      final store = HostStore(paths: paths, binary: hostBinary);
      await store.start();
      expect(store.phase, HostPhase.connected, reason: store.problem);
      store.dispose();
      final l = await link();
      final pid = ((await l.call('host.status'))! as Json)['pid'];
      expect(pid, isNot(host!.pid));
      await l.call('host.shutdown');
      l.close();
    });
  });

  testWidgets('a branch is chosen and made, and a link is weighed, by the host itself', (t) async {
    // Git runs in a sandbox, and there is none there yet.
    if (Platform.isWindows) return;
    await t.runAsync(() async {
      // Not in the system's temporary folder, which is another one in the sandbox on Linux.
      final work = Directory('build/e2e')..createSync(recursive: true);
      final w = work.absolute.createTempSync('w');
      addTearDown(() => w.deleteSync(recursive: true));
      void git(List<String> args) {
        final r = Process.runSync('git', [
          for (final c in ['user.name=t', 'user.email=t@example.com', 'commit.gpgsign=false']) ...[
            '-c',
            c,
          ],
          ...args,
        ], workingDirectory: w.path);
        expect(r.exitCode, 0, reason: '$args: ${r.stderr}');
      }

      git(['init', '-q', '-b', 'main']);
      File('${w.path}/a.txt').writeAsStringSync('one\n');
      git(['add', '-A']);
      git(['commit', '-q', '-m', 'first']);
      final store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      await store.start();
      final id = await store.create('S', workspace: w.path);
      final made = await store.switchBranch(id, 'topic', create: true);
      expect([made.branch, made.said], ['topic', 'topic is new, from what was out']);
      final c = await store.changes(id);
      expect([c.branch, c.shown], ['topic', '']);
      final all = await store.gitBranches(id);
      expect({for (final b in all) (b.name, b.current)}, {('topic', true), ('main', false)});
      expect((await store.switchBranch(id, 'main')).said, 'main is out');
      await expectLater(store.switchBranch(id, '-f'), throwsA(isA<Failed>()));
      await expectLater(
        store.fetch(id),
        throwsA(isA<Failed>().having((e) => e.message, 'why', contains('no remote'))),
      );
      // As a window it is heard, and refused for what it is. Nothing is opened.
      await expectLater(
        store.openLink(id, 'file:///etc/passwd'),
        throwsA(isA<Failed>().having((e) => e.message, 'why', contains('only http and https'))),
      );
      store.dispose();
    });
  });

  testWidgets('an agent works, asks, and is answered, all the way to a file', (t) async {
    await t.runAsync(() async {
      // A provider that would answer, to see that nobody asks it.
      final seen = <String>[];
      final provider = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      provider.listen((r) async {
        seen.add(r.uri.path);
        r.response.statusCode = 500;
        await r.response.close();
      });
      final work = Directory('${dir.path}/w')..createSync();
      final store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      await store.start();
      final c = await store.connect(
        'Fake',
        'openai-compatible',
        url: 'http://127.0.0.1:${provider.port}/v1',
        secret: 'sk-e2e',
      );
      expect(store.connections.single.secret, isTrue);
      // What can be said to a model that is in no list: here nothing. Nobody is asked.
      await store.about(c, 'm');
      expect(store.aboutOf(c, 'm')?.efforts, isEmpty);
      await store.loadLists();
      expect(store.lists.map((l) => l.harness), ['claude'], reason: 'as it is documented');
      // How a program is started: what it must not be is refused, and a secret does not come back.
      await store.setProgram(
        harness: 'goose',
        args: const ['--quiet'],
        vars: const [VarSet('X_TOKEN', value: 'e2e-secret-value', secret: true)],
      );
      expect(store.programs.single.vars.single.value, isNull);
      expect(store.programs.single.args, ['--quiet']);
      await expectLater(
        store.setProgram(
          harness: 'goose',
          args: const [],
          vars: const [VarSet('NODE_OPTIONS', value: 'x')],
        ),
        throwsA(isA<Failed>()),
      );
      await store.removeProgram('goose');
      expect(store.programs, isEmpty);

      // The agent is a program of the person's own that plays a script by the Agent Client
      // Protocol, as the host's own tests have it (`harness/tests/fake`): it asks before it writes,
      // and writes with a tool of its own.
      final mine = Directory('${dir.path}/mine')..createSync();
      final program = '${mine.path}/agent-x${Platform.isWindows ? '.exe' : ''}';
      File(fakeAgent).copySync(program);
      Map<String, Object?> say(Map<String, Object?> m) => {
        'say': {'jsonrpc': '2.0', ...m},
      };
      Map<String, Object?> update(Map<String, Object?> u) => say({
        'method': 'session/update',
        'params': {'sessionId': 's1', 'update': u},
      });
      File('${mine.path}/script.jsonl').writeAsStringSync(
        [
          {
            'hear': {'method': 'initialize'},
          },
          say({
            'id': 0,
            'result': {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}},
          }),
          {
            'hear': {'method': 'session/new'},
          },
          say({
            'id': 1,
            'result': {'sessionId': 's1'},
          }),
          {
            'hear': {
              'method': 'session/prompt',
              'params': {
                'prompt': [
                  {'type': 'text', 'text': 'Make it.'},
                ],
              },
            },
          },
          update({
            'sessionUpdate': 'tool_call',
            'toolCallId': 'c',
            'title': 'Write made.txt',
            'kind': 'edit',
            'status': 'pending',
            'rawInput': {'command': 'write made.txt'},
          }),
          say({
            'id': 5,
            'method': 'session/request_permission',
            'params': {
              'sessionId': 's1',
              'toolCall': {
                'toolCallId': 'c',
                'title': 'Write made.txt',
                'rawInput': {'command': 'write made.txt'},
              },
              'options': [
                {'optionId': 'yes', 'name': 'Yes', 'kind': 'allow_once'},
                {'optionId': 'no', 'name': 'No', 'kind': 'reject_once'},
              ],
            },
          }),
          {
            'hear': {
              'id': 5,
              'result': {
                'outcome': {'outcome': 'selected', 'optionId': 'yes'},
              },
            },
          },
          {'sh': 'printf made > made.txt'},
          update({'sessionUpdate': 'tool_call_update', 'toolCallId': 'c', 'status': 'completed'}),
          update({
            'sessionUpdate': 'agent_message_chunk',
            'messageId': 'd',
            'content': {'type': 'text', 'text': 'Done.'},
          }),
          say({
            'id': 2,
            'result': {'stopReason': 'end_turn'},
          }),
        ].map(json.encode).join('\n'),
      );
      final harness = await store.setProgram(
        name: 'Agent X',
        path: program,
        args: const ['acp'],
        vars: const [],
      );
      final id = await store.create('S', workspace: work.path);
      await store.open(id);
      // Its settings may be read in the folder: a program of a person's own cannot be told not to.
      final agent = await store.addAgent(
        id,
        'Lead',
        Execution(harness: harness),
        Access.ask,
        trust: true,
      );
      Future<void> until(bool Function() f) async {
        final end = DateTime.now().add(const Duration(seconds: 20));
        while (!f()) {
          expect(DateTime.now().isBefore(end), isTrue, reason: 'too long');
          await Future<void>.delayed(const Duration(milliseconds: 10));
          await t.pump();
        }
      }

      final m = store.current!;
      RequestOpened? asked(String about) => [
        for (final r in m.requests.values)
          if (r.opened.subject.contains(about)) r.opened,
      ].firstOrNull;
      await store.prompt(id, agent, 'Make it.');
      // First whether it may be started at all, then what it asks itself.
      await until(() => asked('agent-x acp') != null);
      await store.answer(id, asked('agent-x acp')!, Answer.once);
      await until(() => asked('made.txt') != null);
      final r = asked('made.txt')!;
      expect(File('${work.path}/made.txt').existsSync(), isFalse);
      expect(m.agents[agent]!.phase, AgentPhase.asking);
      await store.answer(id, r, Answer.once);
      await until(() => m.agents[agent]!.ended == Outcome.completed);
      expect(File('${work.path}/made.txt').readAsStringSync(), 'made');
      expect(m.requests, isEmpty);
      expect(m.agents[agent]!.items.last.plain, 'Done.');
      await expectLater(store.answer(id, r, Answer.once), throwsA(isA<Failed>()));
      // What its program runs is listed while it waits to be spoken to again, and is no job to stop.
      final j = (await store.jobs()).single;
      expect([j.session, j.agent, j.job, j.command], [id, agent, 0, 'Agent X']);
      expect(j.processes.first.name, contains('agent-x'));
      expect(seen, isEmpty);
      store.dispose();
      await provider.close(force: true);
    });
    // The program writes with `/bin/sh`, and the host's own tests of programs are of macOS and
    // Linux only (`host/tests/delegated.rs`).
  }, skip: Platform.isWindows);

  testWidgets('an agent wants to know something, and hears what is said', (t) async {
    await t.runAsync(() async {
      final work = Directory('${dir.path}/w')..createSync();
      final store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      await store.start();
      final mine = Directory('${dir.path}/mine')..createSync();
      final program = '${mine.path}/agent-x';
      File(fakeAgent).copySync(program);
      File('${mine.path}/script.jsonl').writeAsStringSync(
        [
          {
            'hear': {'method': 'initialize'},
          },
          {
            'say': {
              'jsonrpc': '2.0',
              'id': 0,
              'result': {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}},
            },
          },
          {
            'hear': {'method': 'session/new'},
          },
          {
            'say': {
              'jsonrpc': '2.0',
              'id': 1,
              'result': {'sessionId': 's1'},
            },
          },
          {
            'hear': {'method': 'session/prompt'},
          },
          // Axiom's own tool, over the server the host gave it.
          {
            'mcp': {
              'name': 'ask',
              'arguments': {
                'questions': [
                  {
                    'head': 'Store',
                    'text': 'Where should it be kept?',
                    'options': [
                      {'label': 'SQLite', 'detail': 'One file'},
                      {'label': 'Postgres'},
                    ],
                  },
                  {'text': 'What is it called?'},
                ],
              },
            },
          },
          {
            'say': {
              'jsonrpc': '2.0',
              'id': 2,
              'result': {'stopReason': 'end_turn'},
            },
          },
        ].map(json.encode).join('\n'),
      );
      final harness = await store.setProgram(
        name: 'Agent X',
        path: program,
        args: const [],
        vars: const [],
      );
      await store.loadHarnesses();
      expect(store.harnesses.firstWhere((h) => h.id == harness).asks, isTrue);
      final id = await store.create('S', workspace: work.path);
      await store.open(id);
      final x = Execution(harness: harness);
      final agent = await store.addAgent(id, 'Lead', x, Access.ask, trust: true);
      Future<void> until(bool Function() f) async {
        final end = DateTime.now().add(const Duration(seconds: 20));
        while (!f()) {
          expect(DateTime.now().isBefore(end), isTrue, reason: 'too long');
          await Future<void>.delayed(const Duration(milliseconds: 10));
          await t.pump();
        }
      }

      final m = store.current!;
      await store.prompt(id, agent, 'Go.');
      await until(() => m.requests.isNotEmpty);
      await store.answer(id, m.requests.values.single.opened, Answer.once);
      // The list comes after, and may still have the request before it.
      await until(() => m.questions.isNotEmpty && store.needs.any((w) => w.need == Need.question));
      final q = m.questions.values.single;
      expect([for (final a in q.asks) a.text], ['Where should it be kept?', 'What is it called?']);
      expect([store.needs.single.need, store.needs.single.question], [Need.question, q.question]);
      const said = [
        Pick('1', options: ['2']),
        Pick('2', words: 'ax'),
      ];
      await expectLater(
        store.reply(id, q, said.sublist(1)),
        throwsA(isA<Failed>().having((f) => f.message, 'why', 'not everything is answered')),
      );
      await store.reply(id, q, said);
      await until(() => m.agents[agent]!.ended == Outcome.completed);
      expect(m.questions, isEmpty);
      final used = json.decode(File('${mine.path}/used.jsonl').readAsStringSync().trim()) as Json;
      expect(used['text'], contains('Where should it be kept?\n- Postgres\nWhat is it called?\n'));
      expect(used['text'], contains('- in their own words: ax'));
      expect(
        m.agents[agent]!.items.map((i) => i.plain).join('|'),
        contains('It asked, and you answered.\nWhere should it be kept?\nPostgres'),
      );
      await expectLater(
        store.dismiss(id, q),
        throwsA(isA<Failed>().having((f) => f.code, 'code', 'not_found')),
      );
      store.dispose();
    });
  }, skip: Platform.isWindows);

  testWidgets('what waits is taken back or said now, and a name is heard once', (t) async {
    await t.runAsync(() async {
      final work = Directory('${dir.path}/w')..createSync();
      var store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      await store.start();
      final mine = Directory('${dir.path}/mine')..createSync();
      final program = '${mine.path}/agent-y';
      File(fakeAgent).copySync(program);
      Map<String, Object?> say(int id, Map<String, Object?> result) => {
        'say': {'jsonrpc': '2.0', 'id': id, 'result': result},
      };
      Map<String, Object?> hears(String text) => {
        'hear': {
          'method': 'session/prompt',
          'params': {
            'prompt': [
              {'type': 'text', 'text': text},
            ],
          },
        },
      };
      void plays(List<Map<String, Object?>> more) => File('${mine.path}/script.jsonl')
          .writeAsStringSync(
            [
              {
                'hear': {'method': 'initialize'},
              },
              say(0, {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}}),
              {
                'hear': {'method': 'session/new'},
              },
              say(1, {'sessionId': 's1'}),
              ...more,
            ].map(json.encode).join('\n'),
          );
      plays([
        hears('One.'),
        {
          'until': {'method': 'session/cancel'},
        },
        say(2, {'stopReason': 'cancelled'}),
      ]);
      final harness = await store.setProgram(
        name: 'Agent Y',
        path: program,
        args: const ['acp'],
        vars: const [],
      );
      final id = await store.create('S', workspace: work.path);
      await store.open(id);
      final agent = await store.addAgent(
        id,
        'Lead',
        Execution(harness: harness),
        Access.ask,
        trust: true,
      );
      Future<void> until(bool Function() f) async {
        final end = DateTime.now().add(const Duration(seconds: 20));
        while (!f()) {
          expect(DateTime.now().isBefore(end), isTrue, reason: 'too long');
          await Future<void>.delayed(const Duration(milliseconds: 10));
          await t.pump();
        }
      }

      AgentModel a() => store.current!.agents[agent]!;
      List<String> waits() => [for (final w in a().waits) w.item.source];
      Future<void> allow() async {
        await until(() => store.current!.requests.isNotEmpty);
        await store.answer(id, store.current!.requests.values.single.opened, Answer.once);
      }

      await store.prompt(id, agent, 'One.');
      await allow();
      await until(() => a().hears == Hears.after && a().waits.isEmpty && a().items.isNotEmpty);
      await store.prompt(id, agent, 'Two.', key: 'k2');
      await store.prompt(id, agent, 'Three.', after: true);
      await until(() => waits().length == 2);
      expect(
        [waits(), a().waits.last.after],
        [
          ['Two.', 'Three.'],
          true,
        ],
      );
      await store.cancel(id, a().run!);
      await until(() => a().ended == Outcome.cancelled);
      expect(waits(), ['Two.', 'Three.'], reason: 'nothing begins by itself');
      final three = a().waits.last.item.id;
      expect(await store.takeBack(id, agent, three), 'Three.');
      await until(() => waits().length == 1);
      await expectLater(
        store.takeBack(id, agent, three),
        throwsA(isA<Failed>().having((e) => e.code, 'code', 'not_found')),
      );
      store.dispose();
      // The host goes, and with it what it remembers.
      host!.kill(ProcessSignal.sigkill);
      await host!.exitCode;
      await startHost();
      plays([
        hears('Two.'),
        say(2, {'stopReason': 'end_turn'}),
      ]);
      store = HostStore(paths: paths, binary: hostBinary, spawn: false);
      await store.start();
      await store.open(id);
      await until(() => store.current?.agents[agent]?.waits.length == 1);
      expect(a().named, contains('k2'));
      final two = a().waits.single.item.id;
      await store.sayNow(id, agent, two);
      await allow();
      await until(() => a().ended == Outcome.completed && a().waits.isEmpty);
      // Said again under its name it is not said again.
      await store.prompt(id, agent, 'Two.', key: 'k2');
      await expectLater(
        store.takeBack(id, agent, two),
        throwsA(isA<Failed>().having((e) => e.code, 'code', 'heard')),
      );
      expect(
        [
          for (final i in a().items)
            if (i.kind == ItemKind.prompt) i.source,
        ],
        ['One.', 'Two.'],
      );
      store.dispose();
    });
  }, skip: Platform.isWindows);
}
