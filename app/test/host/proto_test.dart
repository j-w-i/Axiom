import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:axiom/host/arranged.dart';
import 'package:axiom/host/earlier.dart';
import 'package:axiom/host/git.dart';
import 'package:axiom/host/gone.dart';
import 'package:axiom/host/link.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/pulls.dart';
import 'package:axiom/host/schedule.dart';
import 'package:axiom/host/search.dart';
import 'package:axiom/host/session_model.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final lines = File('../docs/protocol/fixtures.jsonl').readAsLinesSync();
  final head = json.decode(lines.first) as Json;
  final messages = [for (final l in lines.skip(1)) Message.decode(json.decode(l) as Json)];

  test('the client knows every type the host can send', () {
    expect(head['protocol'], protocol);
    expect((head['types']! as List<Object?>).toSet(), Body.types);
    final events = (messages[0] as Events).events;
    expect(events.map((e) => e.seq), [for (var i = 1; i <= Body.types.length; i++) i]);
    expect(events.where((e) => e.body is UnknownBody), isEmpty);
  });

  test('why a run began, what was cut short, and what comes of going on', () {
    // By what they are, wherever they stand.
    final results = [for (final m in messages.whereType<Answered>()) m.result];
    final cut = Waits.decode(
      results
              .whereType<List<Object?>>()
              .expand((l) => l)
              .firstWhere((j) => j is Json && j['need'] == 'cut')!
          as Json,
    );
    expect([cut.need, cut.run, cut.name, cut.snoozed], [Need.cut, 'r_1', 'Lead', false]);
    Continued of(Object? Function(Json) f, Object v) =>
        Continued.decode(results.whereType<Json>().firstWhere((j) => f(j) == v));
    final went = of((j) => j['run'], 'r_3'), forgot = of((j) => j['anew'], true);
    expect([went.run, went.anew, forgot.run, forgot.anew], ['r_3', false, null, true]);
    final awake = Awake.decode(results.whereType<Json>().firstWhere((j) => j.containsKey('stay')));
    expect(
      [awake.stay, awake.held, awake.why],
      [StayAwake.plugged, Held.unavailable, 'no logind here'],
    );
    final began = [
      for (final m in messages.whereType<Events>())
        for (final e in m.events)
          if (e.body case RunStarted(:final why?)) why,
    ];
    expect(began, [Why.itself, Why.continued]);
    expect((Why.decode(null), Why.decode('newer')), (null, Why.unknown));
  });

  Object? answer(int id) => messages.whereType<Answered>().firstWhere((a) => a.id == id).result;

  test('what a search found arrives, with its marks where Dart counts them', () {
    final f = Searched.decode(answer(60)! as Json);
    final [called, said, own] = f.hits;
    expect([f.building, f.more], [true, true]);
    expect([called.session, called.workspace, called.said], ['s_5', '/home/me/lantern', null]);
    final p = said.said!;
    expect([p.agent, p.item, p.by, said.at], ['a_1', 'i_1', 'Main', 7]);
    expect([for (final (a, b) in p.marks) p.snippet.substring(a, b)], ['retry', 'retry']);
    expect(
      [own.said!.by, own.said!.marks],
      [
        '',
        [(0, 5)],
      ],
    );
    final none = Searched.decode(answer(61)! as Json);
    expect([none.hits, none.building, none.more], [isEmpty, false, false]);
    // Marks that are nowhere in it, or lie over each other, are none.
    final odd = FoundSaid.decode({
      'agent': 'a',
      'item': 'i',
      'by': '',
      'snippet': 'abc',
      'marks': [
        [-1, 2],
        [2, 2],
        [0, 2],
        [1, 3],
        [2, 9],
        ['x', 1],
      ],
    });
    expect(odd.marks, [(0, 2)]);
  });

  test('what came of deleting a session arrives', () {
    final asks = Deleted.decode(answer(62)! as Json), gone = Deleted.decode(answer(63)! as Json);
    expect([asks.gone, asks.works, gone.gone, gone.works], [false, true, true, false]);
    expect(
      [for (final o in asks.only) (o.agent, o.name, o.files)],
      [('a_1', 'Lead', 3), ('a_2', 'Reviewer', null)],
    );
    expect(gone.only, isEmpty);
    expect(messages.whereType<Fault>().last.words, deletedWords);
  });

  test('a pull request arrives', () {
    final look = PullLook.decode(answer(90)! as Json);
    expect([look.on, look.branch], ['acme/app', 'fix/cache']);
    final p = look.pull!;
    expect(
      [p.number, p.state, p.draft, p.conflicts, p.cut],
      [12, PullState.open, true, true, true],
    );
    expect(
      [p.url, p.title, p.base, p.head],
      ['https://github.com/acme/app/pull/12', 'Forget what is old', 'main', 'abc'],
    );
    expect(
      [for (final c in p.checks) (c.name, c.state, c.url)],
      [
        ('CI / test', CheckState.failed, 'https://github.com/acme/app/runs/1'),
        ('lint', CheckState.skipped, null),
      ],
    );
    final c = p.comments.single;
    expect(
      [c.id, c.author, c.at, c.path, c.line, c.body],
      ['5', 'bob', '2026-12-22T03:00:00Z', 'a.txt', 3, 'Too late.'],
    );
    expect(PullLook.decode(answer(91)! as Json).pull, isNull);
    final opened = PullOpened.decode(answer(92)! as Json);
    expect([opened.number, opened.url], [13, 'https://github.com/acme/app/pull/13']);
  });

  test('how sessions are arranged arrives', () {
    expect(messages.whereType<SessionsChanged>().single.count, 7);
    final all = [
      for (final j in answer(48)! as List<Object?>) SessionInfo.decode(j! as Json).arranged,
    ];
    expect([all[0].pinned, all[0].place, all[0].named, all[0].away], [true, 'i', true, false]);
    expect([all[1].snoozedAt, all[1].until, all[1].snoozed, all[1].named], [5, 9, true, false]);
    // What was there goes back as it came.
    final before = Before.decode((answer(49)! as List<Object?>).single! as Json);
    expect(Arranged.decode(before.was).aside, 5);
    expect(Arranged.decode(before.was).why, 'after 14 days');
    expect(before.encode(), (answer(49)! as List<Object?>).single);
    expect((answer(51)! as Json)['days'], 14);
    final waits = Waits.decode((answer(50)! as List<Object?>).single! as Json);
    expect([waits.snoozed, waits.need, waits.session], [true, Need.asks, 's_3']);
  });

  test('what a person gave with a message arrives', () {
    final all = Attached.all(answer(80));
    expect(
      [for (final a in all) (a.id, a.name, a.kind, a.bytes, a.width, a.height)],
      [
        ('at_1', 'a shot.png', AttachedKind.image, 34000, 1200, 800),
        ('at_2', 'log.txt', AttachedKind.text, 8, null, null),
      ],
    );
    expect(answer(81), {'data': 'YWI=', 'end': true});
    final with_ = [
      for (final m in messages.whereType<Events>())
        for (final e in m.events)
          if (e.body case ItemStarted(:final attached) when attached.isNotEmpty) attached.single,
    ];
    expect((with_.single.name, with_.single.kind), ('x.bin', AttachedKind.file));
    // As the host writes it (attachments.rs), and as a person may.
    const note =
        '(From Axiom: attached by the person, as files you can read:\n/s/1-a.png (a picture))';
    expect(Attached.wordsOf('Look\n\n$note'), 'Look');
    expect(Attached.wordsOf(note), '');
    expect(Attached.wordsOf('No $note\n\n$note'), 'No $note');
    expect(Attached.wordsOf('Look'), 'Look');
  });

  test('every field arrives', () {
    final b = {for (final e in (messages[0] as Events).events) e.body.runtimeType: e.body};
    final added = b[AgentAdded]! as AgentAdded;
    expect([added.name, added.parent, added.apart], ['Lead', 'a_0', true]);
    final from = added.from!;
    expect([from.agent, from.item, from.kept], ['a_0', 'i_0', true]);
    final x = added.execution;
    expect(
      [x.harness, x.provider, x.model, x.connection, x.effort, x.environment],
      ['axiom', 'anthropic', 'm', 'c_2', 'high', 'e'],
    );
    expect(x.speed, 'fast');
    expect(Execution.decode(x.encode()).encode(), x.encode());
    expect((b[AgentStateChanged]! as AgentStateChanged).state, AgentPhase.asking);
    final ended = b[RunEnded]! as RunEnded;
    expect([ended.outcome, ended.error], [Outcome.failed, 'why']);
    final stop = ended.limit!;
    expect([stop.window, stop.resetsAt, stop.billing], ['5 hours', 1795600000000, true]);
    final full = b[AgentContext]! as AgentContext;
    expect(
      [full.agent, full.used, full.window, full.provenance],
      ['a_1', 84000, 200000, Known.estimated],
    );
    final tool = b[ItemStarted]! as ItemStarted;
    expect([tool.kind, tool.name, (tool.args! as Json)['path']], [ItemKind.tool, 'read', 'x']);
    expect((b[ItemDelta]! as ItemDelta).text, 'tö\n"k"');
    final done = b[ItemEnded]! as ItemEnded;
    expect([done.outcome, (done.result! as Json)['lines']], [Outcome.interrupted, 3]);
    expect((b[RequestOpened]! as RequestOpened).answerable, Answerable.live);
    final u = b[UsageReported]! as UsageReported;
    expect(
      [u.usage.input, u.usage.cacheRead, u.usage.cacheWrite, u.usage.output, u.usage.reasoning],
      [1, 2, 3, 4, 5],
    );
    expect([u.usage.context, u.provenance], [.5, Known.estimated]);
    expect([u.usage.prompt, u.usage.cacheWriteLong], [6, 7]);
    expect([u.of, u.run, u.cut, u.aside], [Covers.turn, 'r_1', true, true]);
    final on = u.on!;
    expect(
      [on.harness, on.lane, on.provider, on.connection],
      ['claude', Lane.program, 'anthropic', 'c_2'],
    );
    expect([on.model, on.answered, on.speed], ['m', 'm-1', 'fast']);
    final cost = u.cost!;
    expect([cost.amount, cost.currency], [.25, 'USD']);
    expect([cost.provenance, cost.of], [Known.estimated, Covers.session]);
    final total = u.totals.single;
    expect([total.model, total.usage.output, total.cost], ['m-1', 8, null]);
    final todo = b[TodoSaid]! as TodoSaid;
    expect([todo.agent, todo.run, todo.text], ['a_1', 'r_1', '# P']);
    expect(
      [for (final s in todo.steps) (s.text, s.state)],
      [('Look', TodoState.done), ('Do', TodoState.doing), ('Say', TodoState.todo)],
    );
    final brought = (b[SessionBrought]! as SessionBrought).from;
    expect(
      [brought.agent, brought.program, brought.at, brought.until],
      ['a_1', 'claude', 2000, 40],
    );
    final left = brought.left;
    expect(
      [left.messages, left.lines, left.secrets, left.beginning, left.end],
      [12, 1, 2, true, true],
    );
    final waits = b[PromptWaits]! as PromptWaits;
    expect([waits.agent, waits.item, waits.after], ['a_1', 'i_3', true]);
    final heard = b[PromptHeard]! as PromptHeard;
    expect([heard.agent, ...heard.items], ['a_1', 'i_3', 'i_4']);
    final taken = b[PromptTaken]! as PromptTaken;
    expect([taken.agent, taken.item], ['a_1', 'i_5']);
    final hears = b[AgentHears]! as AgentHears;
    expect([hears.agent, hears.how], ['a_1', Hears.after]);
    expect((messages[1] as Resync).last, 9);
    final s = SessionInfo.decode(
      ((messages[2] as Answered).result! as List<Object?>).first! as Json,
    );
    expect([s.id, s.lastSeq, s.running], ['s_1', 3, true]);
    expect((messages[3] as Failed).code, 'not_found');
    expect((messages[4] as Fault).words, 'cannot be read');
    final [folder, handed] = messages.whereType<FolderOpened>().toList();
    expect((folder.path, folder.filled), ('/w', null));
    expect(
      (handed.path, handed.filled!.prompt, handed.filled!.hidden),
      ('/w', 'Fix the cache.\nThen test it.', 2),
    );
    final status = (messages[5] as Answered).result! as Json;
    expect([status['damaged'], (status['faults']! as List<Object?>).length], ['why', 1]);
    final cut = (messages[6] as Events).events;
    final begun = cut[0].body as ItemStarted, over = cut[1].body as ItemEnded;
    expect([begun.args, begun.argsCut, tool.argsCut], [null, 300000, 0]);
    expect([over.result, over.resultCut, done.resultCut], [null, 400000, 0]);
  });

  test('what an agent wants to know arrives, and is no request', () {
    final all = [for (final e in (messages[0] as Events).events) e.body];
    final q = all.whereType<QuestionOpened>().single;
    expect([q.question, q.agent, q.run, q.digest], ['w_1', 'a_1', 'r_1', 'd']);
    final (a, b) = (q.asks[0], q.asks[1]);
    expect([a.id, a.head, a.text, a.many, a.own], ['1', 'Store', 'Which one?', true, true]);
    expect(
      [for (final o in a.options) (o.id, o.label, o.detail)],
      [('1', 'SQLite', 'One file'), ('2', 'Postgres', '')],
    );
    expect([b.head, b.text, b.many, b.own, b.options.length], ['', 'Its name?', false, true, 0]);
    final c = all.whereType<QuestionClosed>().single;
    expect([c.question, c.how], ['w_1', Put.answered]);
    expect(
      [for (final p in c.said) p.encode()],
      [
        {
          'id': '1',
          'options': ['2'],
          'words': 'or both',
        },
        {'id': '2', 'words': 'Axiom'},
      ],
    );
    expect(saidOf(q.asks, c.said), 'Which one?\n- Postgres\n- or both\n\nIts name?\nAxiom');
    final waits = messages.whereType<Answered>().firstWhere((m) => m.id == 43).result!;
    final w = Waits.decode((waits as List<Object?>).single! as Json);
    expect([w.need, w.open, w.question, w.request], [Need.question, true, 'w_1', '']);
  });

  test('the limits of the host arrive, with words for how much', () {
    final all = [
      for (final j in (messages[7] as Answered).result! as List<Object?>)
        HostLimit.decode(j! as Json),
    ];
    expect(
      [for (final l in all) (l.of, l.what, l.amount)],
      [
        ('A run', 'Steps', '200'),
        ('A run', 'Output tokens', 'No limit'),
        ('Files', 'One file', '1 KiB'),
        ('Files', 'One command', '10 minutes'),
      ],
    );
    for (final (most, unit, want) in [
      (0, 'bytes', '0'),
      (999, 'count', '999'),
      (1000, 'count', '1\u{a0}000'),
      (1234567, 'parsecs', '1\u{a0}234\u{a0}567'),
      (500, 'bytes', '500 B'),
      (1536, 'bytes', '1536 B'),
      (8 << 20, 'bytes', '8 MiB'),
      (16 << 30, 'bytes', '16 GiB'),
      (1, 'seconds', '1 second'),
      (90, 'seconds', '90 seconds'),
      (3600, 'seconds', '1 hour'),
      (4 * 3600, 'seconds', '4 hours'),
    ]) {
      final l = HostLimit.decode({'of': 'x', 'what': 'y', 'most': most, 'unit': unit});
      expect(l.amount, want);
    }
  });

  test('how much of each plan is used arrives, and that it changed', () {
    Object? result(int id) => messages.whereType<Answered>().firstWhere((m) => m.id == id).result;
    final all = [for (final j in result(41)! as List<Object?>) AccountLimits.decode(j! as Json)];
    expect([for (final a in all) (a.harness, a.connection)], [('claude', 'c_2'), ('codex', null)]);
    expect(all[1].windows, isEmpty);
    final [hours, week] = all[0].windows;
    expect(
      [hours.id, hours.name, hours.kind, hours.used, hours.minutes, hours.reached, hours.known],
      ['five_hour', '5 hours', WindowKind.session, .83, 300, true, Known.reported],
    );
    expect([hours.resetsAt, hours.at], [1795600000000, 1795590000000]);
    // What was not said is not nothing.
    expect(
      [week.kind, week.used, week.resetsAt, week.minutes, week.reached],
      [WindowKind.week, null, null, null, false],
    );
    final w = Waits.decode((result(42)! as List<Object?>).single! as Json);
    expect([w.need, w.resetsAt], [Need.limit, 1795600000000]);
    expect(messages.whereType<LimitsChanged>().single.count, 4);
  });

  test('what a person reads in a folder arrives, and what agents left running', () {
    Object? result(int id) => messages.whereType<Answered>().firstWhere((m) => m.id == id).result;
    final f = FileText.decode(result(9)! as Json);
    expect([f.path, f.size, f.digest, f.kind], ['a/b.png', 8, 'd', 'image']);
    expect([f.text, f.image, f.bytes, f.whole], ['t', 'png', 'iVBORw0KGgo=', true]);
    final l = FileList.decode(result(10)! as Json);
    expect([l.path, l.hidden, l.whole], ['a', 2, false]);
    expect([for (final e in l.entries) (e.name, e.folder)], [('b', true), ('c.rs', false)]);
    final found = FoundLines.decode(result(11)! as Json);
    final h = found.hits.single;
    expect([h.path, h.line, h.text], ['a/c.rs', 4, 'fn x']);
    expect([found.files, found.unread, found.whole, found.ended], [1, 3, false, 'too many files']);
    final j = JobInfo.decode((result(12)! as List<Object?>).single! as Json);
    expect([j.session, j.agent, j.job, j.command], ['s_1', 'a_1', 2, 'npm run dev']);
    expect([j.age, j.ended, j.last], [30, 'ended: exit 1', 'ready\n']);
    final p = j.processes.single;
    expect(
      [p.pid, p.parent, p.name, p.cpuMs, p.memory, p.orphan],
      [41, 1, 'node', 1500, 4096, true],
    );
    expect(p.ports, [5173]);
    final d = FolderInfo.decode((result(14)! as List<Object?>).single! as Json);
    expect(
      [d.id, d.path, d.name, d.pinned, d.access, d.moved],
      ['f_1', '/w', 'Web', true, Access.read, true],
    );
    expect([d.execution!.model, d.execution!.connection], ['m', 'c_2']);
    final c = d.commands.single;
    expect([c.name, c.command, c.icon, c.key], ['Dev', 'npm run dev', 'play', 1]);
    expect(FolderInfo.decode({...d.encode(), 'id': 'f_1'}).encode(), d.encode());
    final term = TerminalInfo.decode((result(15)! as List<Object?>).single! as Json);
    expect(
      [term.terminal, term.session, term.title, term.busy, term.ended],
      ['t_1', 's_1', 'vim', true, 'ended: exit 0'],
    );
    final sc = Screen.decode(result(16)! as Json);
    expect([sc.terminal, sc.version, sc.cols, sc.cursor, sc.title], ['t_1', 7, 80, (0, 5), 'T']);
    expect([sc.back, sc.mostBack, sc.appCursor, sc.bracketed, sc.ended], [3, 40, true, true, null]);
    expect([sc.alternate, sc.mouse, sc.sgr], [true, Mouse.drag, true]);
    expect(sc.text, '\$ red\n');
    final ch = Changes.decode(result(17)! as Json);
    expect(
      [ch.branch, ch.files.single.digest, ch.files.single.kept, ch.repositories, ch.upstream],
      [
        'topic',
        'd1',
        'it is protected',
        ['', 'api'],
        'origin/topic',
      ],
    );
    expect(
      [ch.ahead, ch.behind, ch.against, ch.defaultBranch, ch.hooks],
      [2, 1, 'main', 'main', true],
    );
    expect(ch.shown, 'api');
    final branches = [for (final b in result(130)! as List<Object?>) Branch.decode(b! as Json)];
    expect(
      [for (final b in branches) (b.name, b.remote, b.current, b.upstream, b.at)],
      [('main', false, true, 'origin/main', 1764547200), ('origin/topic', true, false, null, 0)],
    );
    final out = Switched.decode(result(131)! as Json);
    expect([out.branch, out.said], ['topic', 'topic is new, from origin/topic']);
    expect([ch.remote, ch.remoteUrl, ch.whole], ['origin', 'git@example.com:a/b.git', false]);
    final shown = CommitShown.decode(result(18)! as Json);
    expect(
      [shown.commit.id, shown.commit.author, shown.commit.at, shown.commit.subject],
      ['c1', 'Ada', 1700000000, 'S'],
    );
    expect([shown.message, shown.diff, shown.whole], ['S\n\nB', 'x', true]);
    final done = Committed.decode(result(19)! as Json);
    expect(
      [done.commit.subject, done.branch, done.hooks, done.unsigned, done.changed],
      [
        'T',
        'b',
        true,
        true,
        ['a.rs'],
      ],
    );
    final texts = TextsModel.decode(result(24)! as Json);
    expect(
      [texts.connection, texts.name, texts.provider, texts.url, texts.model],
      ['c_3', 'On my desk', 'lm-studio', 'http://127.0.0.1:1234/v1', 'qwen3-4b'],
    );
    final suggested = Suggested.decode(result(25)! as Json);
    expect(
      [suggested.message, suggested.to.name, suggested.to.url, suggested.to.model, suggested.whole],
      ['Add a parser\n\nIt reads more.', 'Work', null, 'claude-haiku-4-5', false],
    );
    expect(suggested.left, [
      (path: '.envrc', why: 'it is protected: a shell runs what is written there'),
    ]);
    final all = [for (final k in result(40)! as List<Object?>) ScheduleInfo.decode(k! as Json)];
    final k = all.first, w = k.what;
    expect([k.id, k.on, k.stopped, k.next], ['k_1', true, null, 1798016400000]);
    expect(
      [w.name, w.workspace, w.access, w.trust, w.apart, w.text, w.execution.connection],
      ['Morning review', '/w', Access.ask, true, true, 'Look at what came in.', 'c_1'],
    );
    expect((w.when as OnDays).days, [1, 2, 3, 4, 5]);
    final turn = k.past.first;
    expect(
      [turn.at, turn.began, turn.came, turn.session, turn.agent, turn.outcome, turn.words],
      [1797930000000, 1797937200000, Came.started, 's_1', 'a_1', Outcome.failed, 'why'],
    );
    expect([turn.before, k.past.last.came, k.past.last.outcome], [2, Came.skipped, null]);
    expect(all[1].stopped, 'It failed 3 times in a row.');
    expect((all[1].what.when as OnceAt).day, '2026-12-24');
    expect((all[2].what.when as EveryMinutes).minutes, 120);
    // As it is said to the host it is what the host says.
    for (final (i, k) in all.indexed) {
      final said = (result(40)! as List<Object?>)[i]! as Json;
      final sent = k.what.encode();
      expect(sent, {for (final f in sent.keys) f: said[f]});
    }
    final b = BrowserInfo.decode((result(20)! as List<Object?>).single! as Json);
    expect(
      [b.session, b.agent, b.url, b.title, b.person],
      ['s_1', 'a_1', 'http://127.0.0.1:5173/', 'App', true],
    );
    final v = BrowserView.decode(result(21)! as Json);
    expect(
      [v.version, v.frame, v.width, v.height, v.person, v.dark, v.loading, v.refused, v.ended],
      [
        7,
        '/9j/',
        1280,
        800,
        true,
        true,
        false,
        ['https://example.com/a.png'],
        null,
      ],
    );
    final runs = HarnessInfo.decode((result(23)! as List<Object?>).single! as Json);
    expect(
      [
        runs.id,
        runs.program,
        runs.runs,
        runs.chosen,
        runs.accountsNeedTrust,
        runs.install,
        runs.access,
      ],
      [
        'dsh',
        null,
        ['anthropic', 'lm-studio'],
        true,
        true,
        'npm install -g @deepseek-ai/dsh@0.2.2-rc.5',
        [Access.read, Access.ask, Access.work],
      ],
    );
    final pointed = Pointed.decode(result(22)! as Json);
    expect(
      [pointed.selector, pointed.text, pointed.styles, pointed.rect, pointed.picture],
      [
        'main > h1.big',
        'Hello',
        [('font-size', '32px')],
        [8.0, 21.5, 300.0, 37.0],
        'iVBO',
      ],
    );
    final red = sc.rows.first.last;
    expect([red.text, red.fg, red.bg, red.style], ['red', '1', '#102030', 17]);
    final e = EditorInfo.decode((result(13)! as List<Object?>).single! as Json);
    expect([e.id, e.name, e.path], ['zed', 'Zed', '/usr/local/bin/zed']);
  });

  test('lists of models and what is said of programs arrive', () {
    Object? first(int n) => ((messages[n] as Answered).result! as List<Object?>).first;
    final l = ModelList.decode(first(8)! as Json), m = l.models.single;
    expect([l.harness, l.connection, l.at], ['axiom', 'c_2', 9]);
    expect([m.id, m.name, m.context], ['m', 'M', 1000]);
    expect(
      [m.efforts, m.speeds],
      [
        ['low', 'max'],
        ['fast'],
      ],
    );
    final p = ProgramInfo.decode(first(9)! as Json);
    expect([p.harness, p.account, p.name, p.path], ['claude', 'c_2', 'N', '/p']);
    expect(p.args, ['a']);
    expect(
      [for (final v in p.vars) (v.name, v.value, v.lasts)],
      [('A', '1', true), ('B', null, false)],
    );
    expect(const VarSet('A', value: 'v', secret: true).encode(), {
      'name': 'A',
      'value': 'v',
      'secret': true,
    });
    expect(const VarSet('A').encode(), {'name': 'A', 'secret': false});
  });

  test('what is newer or malformed keeps its place', () {
    for (final j in [
      {'type': 'x.new', 'a': 1},
      {'type': 'item.delta', 'item': 'i'},
      {'type': 'agent.added', 'agent': 3},
    ]) {
      expect(Event.decode({'seq': 4, 'at': 1, 'body': j}).body, isA<UnknownBody>());
    }
    final odd = Body.decode({'type': 'agent.state', 'agent': 'a', 'state': 'dozing'});
    expect((odd as AgentStateChanged).state, AgentPhase.unknown);
  });

  test('lines survive any cutting', () {
    final text = [for (var i = 0; i < 50; i++) 'line $i é🙂 ${'x' * (i * 7)}'];
    final bytes = utf8.encode('${text.join('\n')}\n');
    final r = Random(3);
    for (var n = 0; n < 50; n++) {
      final s = LineSplitterBytes();
      final got = <String>[];
      var at = 0;
      while (at < bytes.length) {
        final k = min(1 + r.nextInt(90), bytes.length - at);
        got.addAll(s.add(Uint8List.sublistView(bytes, at, at + k)).map(utf8.decode));
        at += k;
      }
      expect(got, text);
    }
  });

  test('an endless line is refused', () {
    final s = LineSplitterBytes();
    expect(() {
      for (var i = 0; i < 200; i++) {
        s.add(Uint8List(65536)..fillRange(0, 65536, 65)).toList();
      }
    }, throwsFormatException);
  });

  group('session model', () {
    Event e(int seq, Body b) => Event(seq, seq, b);
    const x = Execution(harness: 'h');
    List<Event> start() => [
      e(1, const SessionCreated('T', null)),
      e(2, const AgentAdded('a', 'A', x, null)),
      e(3, const ItemStarted('i', 'r', 'a', ItemKind.prose, '', null)),
    ];

    test('deltas then the end give the authoritative text once', () {
      final m = SessionModel('s')..apply(start());
      m.apply([e(4, const ItemDelta('i', 'one\n\n')), e(5, const ItemDelta('i', 'tw'))]);
      final item = m.agents['a']!.items.single;
      expect([item.doc.closed.single.text, item.doc.tail.single.text], ['one', 'tw']);
      m.apply([e(6, const ItemEnded('i', Outcome.completed, 'one\n\ntw', null))]);
      expect(item.doc.closed.map((b) => b.text), ['one', 'tw']);
      expect(item.open, isFalse);
    });

    test('folded history, without deltas, gives the same', () {
      final m = SessionModel('s')
        ..apply([...start(), e(6, const ItemEnded('i', Outcome.completed, 'one\n\ntw', null))]);
      expect(m.agents['a']!.items.single.doc.closed.map((b) => b.text), ['one', 'tw']);
    });

    test('a resync after missing deltas is repaired by the end', () {
      final m = SessionModel('s')..apply(start());
      m.apply([e(4, const ItemDelta('i', 'one'))]);
      m.apply([e(9, const ItemEnded('i', Outcome.completed, 'one and two', null))]);
      expect(m.agents['a']!.items.single.doc.closed.single.text, 'one and two');
    });

    test('repeated events change nothing', () {
      final m = SessionModel('s')..apply(start());
      final d = [e(4, const ItemDelta('i', 'x'))];
      m
        ..apply(d)
        ..apply(d)
        ..apply(start());
      expect(m.agents['a']!.items.single.doc.tail.single.text, 'x');
      expect(m.agents.length, 1);
    });

    test('the end is authoritative: shorter, or the same length with other words', () {
      for (final (streamed, text) in [('a\n\nb\n\nc\n\nd', 'a\n\nb'), ('aaaa', 'bbbb')]) {
        final m = SessionModel('s')..apply(start());
        final i = m.agents['a']!.items.single;
        m.apply([e(4, ItemDelta('i', streamed))]);
        final before = i.doc.revision;
        m.apply([e(5, ItemEnded('i', Outcome.completed, text, null))]);
        expect(i.doc.closed.map((b) => b.text).join('\n\n'), text);
        expect(i.doc.revision, greaterThan(before));
      }
    });

    test('what is not heard stands apart, and is among the rest from when it is', () {
      List<Event> said(int seq, String id, {bool after = false, String by = ''}) => [
        e(seq, ItemStarted(id, 'r', 'a', ItemKind.prompt, by, null)),
        e(seq + 1, ItemEnded(id, Outcome.completed, 'words of $id', null)),
        e(seq + 2, PromptWaits('a', id, after: after)),
      ];
      final m = SessionModel('s')..apply(start());
      final a = m.agents['a']!;
      List<String> items() => [for (final i in a.items) i.id];
      List<(String, bool)> waits() => [for (final w in a.waits) (w.item.id, w.after)];
      m.apply(said(4, 'p1', after: true));
      m.apply([...said(7, 'p2'), ...said(10, 'p3', by: 'Lead')]);
      expect(items(), ['i']);
      expect(waits(), [('p1', true), ('p2', false), ('p3', false)]);
      expect([a.waits.last.others, a.gone], [true, 0]);
      expect(a.said, ['words of p2', 'words of p1'], reason: 'no other agent\'s');
      m.apply([e(13, const PromptWaits('a', 'p1'))]);
      expect(waits().first, ('p1', false));
      m.apply([
        e(14, const ItemStarted('j', 'r', 'a', ItemKind.prose, '', null)),
        e(15, const PromptHeard('a', ['p2', 'p3', 'nobody\'s'])),
        e(16, const PromptTaken('a', 'p1')),
        e(17, const AgentHears('a', Hears.decides)),
      ]);
      expect(items(), ['i', 'j', 'p2', 'p3']);
      expect([a.waits, a.last!.id, a.hears], [isEmpty, 'p3', Hears.decides]);
      expect(a.said, ['words of p1', 'words of p2'], reason: 'what was taken back comes first');
      // Cut in two between them: it has been shown by then.
      final cut = said(18, 'p4');
      m.apply(cut.sublist(0, 2));
      expect([items().last, a.gone], ['p4', 0]);
      m.apply(cut.sublist(2));
      expect([items().last, a.gone, a.waits.single.item.id], ['p3', 1, 'p4']);
      // Not taken after all, it waits again.
      m
        ..apply([
          e(21, const PromptHeard('a', ['p4'])),
        ])
        ..apply([e(22, const PromptWaits('a', 'p4'))]);
      expect([items().last, a.waits.single.item.id], ['p3', 'p4']);
    });

    test('an agent does not run after its run has ended', () {
      final m = SessionModel('s')
        ..apply([
          ...start(),
          e(4, const RunStarted('r', 'a')),
          e(5, const AgentStateChanged('a', AgentPhase.running)),
          e(6, const RunEnded('r', Outcome.failed, '429 from the provider')),
        ]);
      final a = m.agents['a']!;
      expect(
        [a.phase, a.ended, a.error],
        [AgentPhase.failed, Outcome.failed, '429 from the provider'],
      );
    });

    test('how full a context is stands until it is said again, or is not known', () {
      final m = SessionModel('s')..apply(start());
      final a = m.agents['a']!;
      List<Object?> now() => [a.context, a.contextUsed, a.contextWindow, a.contextKnown];
      m.apply([e(4, const AgentContext('a', 50, null, Known.reported))]);
      expect(now(), [null, 50, null, Known.reported]);
      m.apply([e(5, const AgentContext('a', 50, 200, Known.reported))]);
      expect(now(), [.25, 50, 200, Known.reported]);
      // What was used in a turn, or beside the conversation, says nothing of it.
      m.apply([
        e(6, UsageReported('a', Usage.decode({'output': 9}), Known.reported)),
        e(
          7,
          UsageReported('a', Usage.decode({'context': .9}), Known.reported, cut: true, aside: true),
        ),
        e(8, UsageReported('a', Usage.decode({'context': .9}), Known.reported, cut: true)),
      ]);
      expect(now(), [.25, 50, 200, Known.reported]);
      m.apply([
        e(9, UsageReported('a', Usage.decode({'context': .5}), Known.reported)),
      ]);
      expect(now(), [.5, null, null, Known.reported]);
      m.apply([e(10, const AgentContext('a', null, null, Known.reported))]);
      expect(now().take(3), [null, null, null]);
      // Another model has another window.
      m.apply([e(11, const AgentContext('a', 50, 200, Known.reported))]);
      m.apply([e(12, const AgentChanged('a', Execution(harness: 'h', effort: 'low'), null))]);
      expect(a.context, .25);
      m.apply([e(13, const AgentChanged('a', Execution(harness: 'h', model: 'n'), null))]);
      expect(now(), [null, null, null, Known.unknown]);
    });

    test('a limit is known until it works again', () {
      const stop = LimitStop(window: '5 hours', resetsAt: 9);
      final m = SessionModel('s')
        ..apply([
          ...start(),
          e(4, const RunStarted('r', 'a')),
          e(5, const RunEnded('r', Outcome.failed, 'no more', limit: stop)),
        ]);
      expect(m.agents['a']!.limit?.window, '5 hours');
      m.apply([e(6, const RunStarted('r2', 'a'))]);
      expect(m.agents['a']!.limit, isNull);
    });

    test('names cannot hide or reorder anything', () {
      final rlo = String.fromCharCode(0x202E);
      final m = SessionModel('s')
        ..apply([
          e(1, SessionCreated('a${rlo}b\nc', null)),
          e(2, AgentAdded('a', 'x${rlo}y', x, null)),
        ]);
      expect(m.title, 'a\u{FFFD}b c');
      expect(m.agents['a']!.name, 'x\u{FFFD}y');
    });

    test('a batch notifies each listener once', () {
      final m = SessionModel('s')..apply(start());
      var items = 0, sessions = 0;
      m.addListener(() => sessions++);
      m.agents['a']!.items.single.addListener(() => items++);
      m.apply([for (var i = 4; i < 104; i++) e(i, const ItemDelta('i', 'x '))]);
      expect([items, sessions], [1, 0]);
    });

    test('events for things never seen are counted, not fatal', () {
      final m = SessionModel('s')
        ..apply([
          e(1, const ItemStarted('i', 'r', 'ghost', ItemKind.prose, '', null)),
          e(2, const ItemDelta('i', 'x')),
          e(3, const ItemEnded('zz', Outcome.completed, '', null)),
          e(4, const RequestClosed('q', 'x')),
          e(5, const UnknownBody('new')),
        ]);
      expect([m.seq, m.unknown], [5, 2]);
    });
  });

  test('what was used arrives, and what nobody said stays unknown', () {
    final u = UsedSum.decode(answer(70)! as Json), r = u.rows.single;
    expect((u.more, r.key, r.harness, r.name), (1, 'c_1', 'codex', null));
    expect((r.input, r.cacheRead, r.cacheWrite, r.output, r.reasoning), (1200, 80, null, 40, null));
    expect((r.tokens, r.known), (1320, Known.reported));
    expect((r.runs, r.untold, r.unpriced), (3, 1, 2));
    expect(
      [for (final c in u.all.costs) (c.amount, c.currency, c.paid, c.known)],
      [(1.5, 'USD', false, Known.estimated), (.25, 'USD', true, Known.reported)],
    );
    expect(UsedRow.decode(const {}).tokens, null);
  });

  test('how the host is arrives', () {
    final r = Report.decode(answer(71)! as Json);
    expect(r.wrong, ['1 session cannot be read or written.']);
    expect(r.text, 'Axiom 0.0.1 on linux x86_64, up 61 s\n');
  });

  test('earlier conversations arrive', () {
    Object? result(int id) => messages.whereType<Answered>().firstWhere((m) => m.id == id).result;
    final l = Looked.decode(result(26)! as Json);
    expect([l.whole, l.packed, l.conversations.length], [false, 3, 2]);
    final c = l.conversations.first;
    expect([c.title, c.at, c.bytes, c.session], ['Mend the parser', 1766000000000, 48213, 's_2']);
    expect([l.conversations.last.title, l.conversations.last.session], ['', null]);
    final b = [for (final j in result(27)! as List<Object?>) Brought.decode(j! as Json)];
    expect([b[0].id, b[0].session, b[0].before, b[0].why], ['0b1f', 's_2', true, null]);
    expect([b[1].session, b[1].before, b[1].why], [null, false, 'it is not there any more']);
    final o = Original.decode(result(28)! as Json);
    expect([o.agent, o.program, o.state], ['a_1', 'claude', OriginalState.changed]);
    expect(
      Original.decode(const {'agent': 'a', 'program': 'p', 'state': 'of tomorrow'}).state,
      OriginalState.unknown,
    );
  });
}
