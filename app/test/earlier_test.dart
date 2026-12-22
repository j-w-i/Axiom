import 'dart:async';

import 'package:axiom/host/earlier.dart';
import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/shell/bring.dart';
import 'package:axiom/shell/outside.dart' as outside;
import 'package:axiom/shell/shell.dart';
import 'package:axiom/transcript/transcript_view.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/overlay.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, check, settled, working;
import 'shot.dart';

const claude = HarnessInfo(
  'claude',
  'Claude Code',
  program: '/bin/claude',
  access: [Access.read, Access.work],
  accounts: 'claude-code',
);
const codex = HarnessInfo(
  'codex',
  'Codex',
  program: '/bin/codex',
  needsTrust: true,
  access: [Access.read, Access.ask, Access.work],
);

/// Has earlier conversations.
class Kept extends Asked {
  Kept() {
    harnesses = const [claude, codex];
  }
  Looked has = Looked([
    Conversation('c1', 'Mend the parser', at: _day(22, 9), bytes: 48213),
    Conversation('c2', 'Why is the cache cold after a restart?', at: _day(21, 17), bytes: 1830000),
    Conversation('c3', 'Release notes', at: _day(19, 11), bytes: 9120, session: 's_old'),
    Conversation('c4', '', at: _day(2, 8), bytes: 310),
  ], packed: 3);
  List<Brought> comes = const [];
  OriginalState? stands;
  Completer<void>? held;

  static int _day(int d, int h) => DateTime(2026, 11, d, h, 5).millisecondsSinceEpoch;

  @override
  Future<Looked> earlier(String folder, String program, {String? account}) async {
    calls.add(['look', folder, program, ?account]);
    await held?.future;
    if (failure case final f?) throw f;
    return has;
  }

  @override
  Future<List<Brought>> bring(
    String folder,
    String program,
    List<String> ids, {
    required Access access,
    String? account,
    bool trust = false,
  }) async {
    calls.add(['bring', folder, program, ids, access, trust]);
    if (failure case final f?) throw f;
    return comes;
  }

  @override
  Future<Original?> original(String session) async {
    calls.add(['original', session]);
    return stands == null ? null : Original('a', 'claude', stands!);
  }
}

/// A session as one that was brought in is written, with [more] said in it here.
SessionModel broughtIn({List<Body> more = const [], LeftOut left = const LeftOut()}) {
  var n = 0;
  final all = <Body>[
    const SessionCreated('Mend the parser', '/w'),
    const AgentAdded('a', 'Lead', Execution(harness: 'claude'), null, access: Access.work),
    const AgentStateChanged('a', AgentPhase.waiting),
    SessionBrought(BroughtIn('a', 'claude', 'c1', at: 1, until: 17, left: left)),
    const RunStarted('r1', 'a'),
    const ItemStarted('i1', 'r1', 'a', ItemKind.prompt, '', null),
    const ItemEnded('i1', Outcome.completed, 'Mend the parser. It drops the last line.', null),
    const ItemStarted('i2', 'r1', 'a', ItemKind.prose, '', null),
    const ItemEnded('i2', Outcome.completed, 'I look at how it reads lines.', null),
    const ItemStarted('i3', 'r1', 'a', ItemKind.tool, 'Read', null),
    const ItemEnded('i3', Outcome.completed, '', null),
    const ItemStarted('i4', 'r1', 'a', ItemKind.tool, 'Bash', null),
    const ItemEnded('i4', Outcome.failed, '', null),
    const ItemStarted('i5', 'r1', 'a', ItemKind.prose, '', null),
    const ItemEnded(
      'i5',
      Outcome.completed,
      'The last line had no end, and was dropped. It is kept now, with a test for it.',
      null,
    ),
    const AgentStateChanged('a', AgentPhase.waiting),
    const RunEnded('r1', Outcome.completed, null),
    ...more,
  ];
  return SessionModel('s')..apply([for (final b in all) Event(++n, n, b)]);
}

void main() {
  Finder button(String label) =>
      find.byWidgetPredicate((w) => w is AxButton && w.label.startsWith(label));
  AxButton of(WidgetTester t, String label) => t.widget<AxButton>(button(label));
  final folder = find.byWidgetPredicate((w) => w is AxField && w.label == 'Folder');

  Future<void> press(WidgetTester t, Finder f) async {
    await t.ensureVisible(f);
    await t.tap(f);
    await settled(t);
  }

  Future<List<String>> page(
    WidgetTester t,
    Kept s, {
    String? at = '/w/parser',
    AxTheme theme = const AxTheme(),
    Size size = const Size(820, 860),
    double textScale = 1,
  }) async {
    addTearDown(s.dispose);
    final opened = <String>[];
    await mount(
      t,
      Builder(
        builder: (context) => ColoredBox(
          color: Ax.of(context).colors.canvas.fill,
          child: BringPage(s, folder: at, onOpen: opened.add, onDone: () => opened.add('done')),
        ),
      ),
      size: size,
      theme: theme,
      textScale: textScale,
    );
    await settled(t);
    return opened;
  }

  Future<void> shell(WidgetTester t, Kept s) async {
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(t, PrefsScope(prefs, child: Shell(s)), size: const Size(1280, 860), dpr: 1.5);
    await settled(t);
  }

  testWidgets('nothing is looked for before its person says so', (t) async {
    final s = Kept();
    await page(t, s, at: null);
    expect(of(t, 'Look').onPressed, isNull, reason: 'no folder is named');
    await t.enterText(folder, '/w/parser');
    await settled(t);
    expect(s.calls, isEmpty);
    await snap(t, 'earlier-asks');
    await press(t, button('Look'));
    expect(s.calls, [
      ['look', '/w/parser', 'claude'],
    ]);
  });

  testWidgets('what there is, what is here, and what they can hold', (t) async {
    final s = Kept();
    final opened = await page(t, s);
    await press(t, button('Look'));
    expect(find.textContaining('These can hold secrets you pasted.'), findsOneWidget);
    expect(
      find.textContaining('3 older conversations, of whatever folder, are compressed'),
      findsOne,
    );
    expect(find.text('2026-11-22 09:05 · 48 kB'), findsOneWidget);
    expect(find.text('Without a title'), findsOneWidget);
    // One that is here is opened, and not chosen.
    expect(check('Release notes'), findsNothing);
    expect(of(t, 'Bring in').onPressed, isNull);
    await press(t, find.text('Mend the parser'));
    await press(t, check('Why is the cache'));
    expect(of(t, 'Bring in').label, 'Bring in 2');
    await snap(t, 'earlier-found');
    await press(t, check('All 3'));
    expect(of(t, 'Bring in').label, 'Bring in 3');
    await press(t, check('All 3'));
    expect(of(t, 'Bring in').onPressed, isNull);
    await press(t, button('Open'));
    expect(opened, ['s_old']);
  });

  testWidgets('one is opened, and of several it is said what came of each', (t) async {
    final s = Kept()..comes = const [Brought('c1', session: 's_1')];
    final opened = await page(t, s);
    await press(t, button('Look'));
    await press(t, check('Mend the parser'));
    await press(t, button('Bring in'));
    // Claude Code has no mode that asks: it works, as a new session of it would.
    expect(s.calls.last, [
      'bring',
      '/w/parser',
      'claude',
      ['c1'],
      Access.work,
      false,
    ]);
    expect(opened, ['s_1']);
    s.comes = const [
      Brought('c1', session: 's_1', before: true),
      Brought('c2', why: 'it is not there any more'),
    ];
    await press(t, check('Why is'));
    await press(t, button('Bring in'));
    expect((s.calls.last[3]! as List<Object?>), ['c1', 'c2'], reason: 'c1 was still chosen');
    expect(find.text('Not brought in: it is not there any more'), findsOneWidget);
    expect(button('Open'), findsNWidgets(2));
    // Also to who cannot see it: the row is one control, and this is what it is called.
    expect(
      find.bySemanticsLabel(RegExp('^Why is the cache.*Not brought in: it is not there')),
      findsOneWidget,
    );
    await snap(t, 'earlier-came');
    // Another folder is another list.
    await t.enterText(folder, '/w/other');
    await settled(t);
    expect(find.text('Mend the parser'), findsNothing);
  });

  testWidgets('a program that cannot ignore the folder\'s settings needs a yes', (t) async {
    final s = Kept()..comes = const [Brought('c1', session: 's_1')];
    await page(t, s, theme: const AxTheme(colors: AxColors.light));
    await press(t, find.bySemanticsLabel(RegExp('From')));
    await press(
      t,
      find.descendant(of: find.byType(AxMenu<(String, String?)>), matching: find.text('Codex')),
    );
    await press(t, button('Look'));
    await press(t, check('Mend the parser'));
    expect(of(t, 'Bring in').onPressed, isNull);
    expect(find.text('Allow the folder\'s settings first.'), findsOneWidget);
    await snap(t, 'earlier-codex-light');
    await press(t, check('Use this folder'));
    await press(t, button('Bring in'));
    expect(s.calls.last, [
      'bring',
      '/w/parser',
      'codex',
      ['c1'],
      Access.ask,
      true,
    ]);
  });

  testWidgets('what goes wrong is said, and what comes too late is not shown', (t) async {
    final s = Kept()..failure = const Failed(1, 'bad_request', '/no is not a folder');
    await page(t, s);
    await press(t, button('Look'));
    expect(find.text('/no is not a folder'), findsOneWidget);
    expect(of(t, 'Look').onPressed, isNotNull);
    s
      ..failure = null
      ..held = Completer();
    await press(t, button('Look'));
    expect(of(t, 'Looking').onPressed, isNull);
    await t.enterText(folder, '/w/other');
    s.held!.complete();
    await settled(t);
    expect(find.text('Mend the parser'), findsNothing);
    s.has = const Looked([]);
    await press(t, button('Look'));
    expect(find.text('Claude Code has no conversations of this folder.'), findsOneWidget);
    s.has = Looked([
      for (var i = 0; i < 120; i++) Conversation('x$i', 'Talk $i', at: 0, bytes: 10),
    ], whole: false);
    await press(t, button('Look again'));
    expect(find.text('Talk 49'), findsOneWidget);
    expect(find.text('Talk 50'), findsNothing);
    await press(t, button('Show 50 more'));
    expect(find.text('Talk 99'), findsOneWidget);
    expect(find.textContaining('Not all of Claude Code\'s files'), findsOneWidget);
  });

  testWidgets('it fits with large words in little room', (t) async {
    final s = Kept();
    await page(t, s, size: const Size(420, 1100), textScale: 1.5);
    await press(t, button('Look'));
    await press(t, check('Mend the parser'));
    expect(t.takeException(), isNull);
    await snap(t, 'earlier-narrow');
  });

  testWidgets('in the smallest window, with words twice as large, nothing is cut or hidden', (
    t,
  ) async {
    const small = Size(760, 520);
    final s = Kept()
      ..comes = const [Brought('c1', why: 'it leads out of the program\'s own folder')];
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    s
      ..stands = OriginalState.changed
      ..current = broughtIn(left: const LeftOut(secrets: 2, lines: 2, beginning: true, end: true));
    await mount(t, PrefsScope(prefs, child: Shell(s)), size: small, dpr: 1, textScale: 2);
    await settled(t);
    expect(t.takeException(), isNull);
    await snap(t, 'earlier-session-small');
    final field = t.getRect(find.byType(EditableText).last);
    expect((Offset.zero & small).contains(field.center), isTrue, reason: 'it can be written to');
  });

  testWidgets('the page in little room with words twice as large', (t) async {
    final s = Kept()
      ..comes = const [Brought('c1', why: 'it leads out of the program\'s own folder')];
    await page(t, s, size: const Size(500, 520), textScale: 2);
    await press(t, button('Look'));
    await press(t, check('Mend the parser'));
    await press(t, button('Bring in'));
    expect(t.takeException(), isNull);
    expect(find.textContaining('Not brought in: it leads out'), findsOneWidget);
    await snap(t, 'earlier-small');
  });

  testWidgets('it is reached from a folder, from a new session and from the search', (t) async {
    outside.folders = (_) async => '/w/chosen';
    final s = Kept()..current = working();
    await shell(t, s);
    await press(t, find.bySemanticsLabel('Settings of w'));
    await snap(t, 'earlier-menu');
    await press(t, find.text('Bring in earlier conversations…'));
    expect(t.widget<AxField>(folder).controller!.text, '/w');
    await press(t, button('Choose…'));
    expect(t.widget<AxField>(folder).controller!.text, '/w/chosen');
    await snap(t, 'earlier-shell');
    await press(t, button('Done'));
    expect(find.byType(BringPage), findsNothing);
    await press(t, find.text('New session'));
    await snap(t, 'earlier-start');
    await press(t, find.text('Bring in earlier conversations'));
    expect(t.widget<AxField>(folder).controller!.text, '/w');
  });

  test('what was said elsewhere is told from what is said here', () {
    final m = broughtIn(
      left: const LeftOut(secrets: 1, lines: 2, beginning: true),
      more: const [
        RunStarted('r2', 'a'),
        ItemStarted('i6', 'r2', 'a', ItemKind.prompt, '', null),
        ItemEnded('i6', Outcome.completed, 'Go on', null),
      ],
    );
    final all = m.agents['a']!.items;
    expect(
      [for (final i in all) (i.id, i.elsewhere)],
      [for (var i = 1; i <= 5; i++) ('i$i', true), ('a brought', false), ('i6', false)],
    );
    expect(
      all[5].plain,
      'Up to here from Claude Code. What tools were given and gave, thinking and pictures were not '
      'brought in. It went on from another conversation, which is not here. 2 parts were too long '
      'to be read. 1 thing that looked like a key was taken out.',
    );
    expect((m.goesOn, broughtIn().goesOn), (true, false));
    // Read again from where it was, nothing is marked twice.
    m.apply(const [Event(17, 17, RunEnded('r1', Outcome.completed, null))]);
    expect(m.agents['a']!.items.length, 7);
  });

  testWidgets('one that went on elsewhere is said before the first message', (t) async {
    final s = Kept()
      ..stands = OriginalState.changed
      ..current = broughtIn(left: const LeftOut(secrets: 1));
    await shell(t, s);
    expect(find.textContaining('went on in Claude Code after it was brought in'), findsOneWidget);
    expect(
      find.descendant(
        of: find.byType(TranscriptView),
        matching: find.textContaining('Up to here from Claude Code'),
      ),
      findsOneWidget,
    );
    await snap(t, 'earlier-session');
    // It goes on here: nothing more to be said of it.
    s.current!.apply(const [
      Event(18, 18, RunStarted('r2', 'a')),
      Event(19, 19, ItemStarted('i6', 'r2', 'a', ItemKind.prompt, '', null)),
    ]);
    await settled(t);
    expect(find.textContaining('went on in Claude Code after'), findsNothing);
  });

  testWidgets('one that stands as it did needs no word; one that is gone does', (t) async {
    final s = Kept()
      ..stands = OriginalState.same
      ..current = broughtIn();
    await shell(t, s);
    expect(s.calls, contains(equals(['original', 's'])));
    expect(find.textContaining('after it was brought in'), findsNothing);
    s.stands = OriginalState.gone;
    // Its person was elsewhere, and is back.
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settled(t);
    expect(find.textContaining('is not where it was'), findsOneWidget);
  });

  testWidgets('a session that began here asks nothing of the kind', (t) async {
    final s = Kept()..current = working();
    await shell(t, s);
    expect(s.calls.where((c) => c.first == 'original'), isEmpty);
    expect(s, isA<HostStore>());
  });
}
