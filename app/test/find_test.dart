import 'dart:async';

import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/search.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/shell/find.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/transcript/transcript_view.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/press.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'keys_test.dart' show chord, ctrl;
import 'shot.dart';

final _now = DateTime.now().millisecondsSinceEpoch;
const _minute = 60000;

FoundSession said(
  String session,
  String title,
  String by,
  String snippet, {
  String word = 'retry',
  String item = 'i40',
  int ago = 5,
}) => FoundSession(
  session,
  title,
  _now - ago * _minute - 1000,
  workspace: '/home/me/lantern',
  said: FoundSaid('b', item, by, snippet, [
    for (final m in word.allMatches(snippet)) (m.start, m.end),
  ]),
);

/// A host of which only sessions are asked for.
class Finds extends HostStore {
  Finds(int n) : super(paths: HostPaths('/nonexistent'), binary: null, spawn: false) {
    phase = HostPhase.connected;
    sessions = [
      for (var i = 0; i < n; i++)
        SessionInfo.decode({
          'id': 's$i',
          'title': i.isEven ? 'Retry of the net $i' : 'Lamp $i',
          'workspace': '/home/me/lantern',
          'created': i,
          'updated': 100 - i,
          'last_seq': 1,
          'running': false,
        }),
    ];
  }
  final asked = <String>[];
  Completer<Searched>? gate;
  Searched found = const Searched([]);
  Object? failure;
  @override
  Future<Searched> search(String words) async {
    asked.add(words);
    if (gate case final g?) return g.future;
    if (failure case final f?) throw f;
    return found;
  }

  void show() => notifyListeners();
  @override
  void seen(String session, String agent) {}
  @override
  Future<void> open(String id) async {
    current = SessionModel(id);
    notifyListeners();
  }
}

/// A session of two agents that comes in pages, the second of which has what is looked for.
List<List<Event>> pages() {
  var n = 0;
  Event e(Body b) => Event(++n, n, b);
  List<Event> item(String agent, int i, ItemKind kind, String text) => [
    e(ItemStarted('i$i', 'r', agent, kind, '', null)),
    e(ItemEnded('i$i', Outcome.completed, text, null)),
  ];
  return [
    [
      e(const SessionCreated('Net', '/home/me/lantern')),
      e(const AgentAdded('a', 'Lead', Execution(harness: 'claude'), null)),
      e(const AgentAdded('b', 'Reviewer', Execution(harness: 'claude'), null)),
      for (var i = 0; i < 30; i++) ...item('b', i, ItemKind.prose, 'Before $i.\n\nAnd more.'),
    ],
    [
      ...item('b', 40, ItemKind.prose, '${'Filler.\n\n' * 40}Here the retry waits too long.'),
      for (var i = 50; i < 80; i++) ...item('b', i, ItemKind.prose, 'After $i.\n\nAnd more.'),
    ],
  ];
}

void main() {
  Future<Finds> shell(
    WidgetTester t, {
    int sessions = 2,
    AxTheme theme = const AxTheme(),
    Size size = const Size(1100, 760),
    double textScale = 1,
  }) async {
    final s = Finds(sessions);
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(prefs, child: Shell(s)),
      size: size,
      theme: theme,
      textScale: textScale,
    );
    await chord(t, [ctrl, LogicalKeyboardKey.keyK]);
    await t.pump();
    return s;
  }

  final field = find.descendant(of: find.byType(SearchBox), matching: find.byType(EditableText));
  Future<void> type(WidgetTester t, String words) async {
    await t.enterText(field, words);
    await t.pump(SearchBox.rest);
    await t.pump(const Duration(milliseconds: 50));
  }

  List<String> rows(WidgetTester t) => [
    for (final p in t.widgetList<Pressable>(
      find.descendant(of: find.byType(ListView).last, matching: find.byType(Pressable)),
    ))
      if (find
          .descendant(of: find.byType(SearchBox), matching: find.byWidget(p))
          .evaluate()
          .isNotEmpty)
        '${(p.selected ?? false) ? '>' : ''}${p.label}${p.onPressed == null ? ' (not now)' : ''}',
  ];

  final some = Searched([
    const FoundSession('s0', 'Retry of the net 0', 5, workspace: '/home/me/lantern'),
    const FoundSession('old', 'A retry of long ago', 5, workspace: '/home/me/attic'),
    said('s1', 'Lamp 1', '', 'why does the retry wait so long? One retry is enough'),
    said(
      's9',
      'The socket and what listens on it',
      'Reviewer',
      '…and then the client begins again from what it had, which is a retry in all but its name and',
      ago: 60 * 30,
    ),
  ]);

  testWidgets('what was said stands under what is called so, and is chosen with the keys', (
    t,
  ) async {
    final sem = t.ensureSemantics();
    final s = await shell(t)
      ..found = some;
    await type(t, 'retry');
    expect(s.asked, ['retry']);
    expect(rows(t), [
      '>Retry of the net 0',
      'Pin this session',
      'Set this session aside',
      'Delete this session…',
      'A retry of long ago',
      'Lamp 1',
      'The socket and what listens on it',
    ]);
    expect(find.text('Said'), findsOneWidget);
    expect(
      find.bySemanticsLabel(RegExp('Lamp 1')).evaluate().isNotEmpty &&
          t
              .widgetList<Pressable>(find.byType(Pressable))
              .any((p) => p.hint?.startsWith('You, 5 min: why does the retry') ?? false),
      isTrue,
    );
    for (var i = 0; i < 5; i++) {
      await t.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    }
    await t.pump();
    expect(rows(t)[5], '>Lamp 1');
    await snap(t, 'find-said');
    // One that the list does not have is opened like any other.
    await t.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await t.pump();
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect((find.byType(SearchBox).evaluate().length, s.current?.id), (0, 'old'));
    sem.dispose();
  });

  testWidgets('light, narrow and with large letters', (t) async {
    final s = await shell(
      t,
      theme: const AxTheme(colors: AxColors.light),
      size: const Size(620, 760),
      textScale: 1.6,
    );
    s.found = Searched(some.hits, building: true);
    await type(t, 'retry');
    expect(find.text('Older sessions are still being read'), findsOneWidget);
    await snap(t, 'find-said-large');
  });

  testWidgets('a late answer is not shown, and there is one question at a time', (t) async {
    final s = await shell(t)
      ..found = some;
    await type(t, 'retry');
    final gate = s.gate = Completer<Searched>();
    await type(t, 'socket');
    // What was found for other words is seen, and cannot be gone to.
    expect(rows(t), ['Lamp 1 (not now)', 'The socket and what listens on it (not now)']);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect((find.byType(SearchBox).evaluate().length, s.current?.id), (1, 's0'));
    await type(t, 'socket li');
    await type(t, 'nothing');
    expect(s.asked, ['retry', 'socket']);
    s.gate = null;
    s.found = const Searched([]);
    gate.complete(Searched([said('x', 'Too late', '', 'socket')]));
    await t.pump();
    await t.pump();
    expect(s.asked, ['retry', 'socket', 'nothing']);
    expect(find.text('Too late'), findsNothing);
    expect(find.text('No results'), findsOneWidget);
    // No words: nothing is asked, and nothing of before is shown.
    s.found = some;
    await type(t, 'retry');
    await type(t, ' ');
    expect((s.asked.length, find.text('Said').evaluate().length), (4, 0));
    // A box that is closed asks nothing any more.
    await t.enterText(field, 'retry');
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.pump();
    await t.pump(const Duration(seconds: 1));
    expect(s.asked.length, 4);
  });

  testWidgets('what cannot be searched is said, and what is called so is there', (t) async {
    final s = await shell(t)
      ..failure = 'no';
    await type(t, 'retry');
    expect(rows(t).first, '>Retry of the net 0');
    expect(find.text('What was said could not be searched'), findsOneWidget);
    s.failure = null;
    s.found = Searched(some.hits, more: true);
    await type(t, 'retry ');
    expect(find.text('There is more. Another word narrows it.'), findsOneWidget);
  });

  testWidgets('what was written while there was no host is looked for when there is', (t) async {
    final s = await shell(t)
      ..found = some
      ..phase = HostPhase.unreachable
      ..show();
    await t.pump();
    await type(t, 'retry');
    expect(s.asked, isEmpty);
    s
      ..phase = HostPhase.connected
      ..show();
    await t.pump();
    await t.pump();
    expect(s.asked, ['retry']);
    expect(find.text('Said'), findsOneWidget);
  });

  testWidgets('many of a name leave room for what was said', (t) async {
    final s = await shell(t, sessions: 40)
      ..found = some;
    await type(t, 'retry');
    expect(find.text('Show 18 more'), findsOneWidget);
    for (var i = 0; i < 8; i++) {
      await t.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    }
    await t.pump();
    expect(rows(t).singleWhere((r) => r.startsWith('>')), '>The socket and what listens on it');
    await snap(t, 'find-many');
    for (var i = 0; i < 2; i++) {
      await t.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    }
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect((find.textContaining(' more').evaluate().length, s.current?.id), (0, 's0'));
    expect(find.byType(SearchBox), findsOneWidget);
  });

  testWidgets('going to what was said opens its session at the place', (t) async {
    final s = await shell(t)
      ..found = Searched([
        said('s9', 'Net', 'Reviewer', '…Here the retry waits', word: 'the retry'),
      ]);
    await type(t, 'waits');
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    final all = pages();
    s.current!.apply(all[0]);
    s.show();
    await t.pump(const Duration(milliseconds: 500));
    s.current!.apply(all[1]);
    // It is looked for beside the screen's own work.
    for (var i = 0; i < 20; i++) {
      await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await t.pump(const Duration(milliseconds: 20));
    }
    final place = find.textContaining('Here the retry waits too long', findRichText: true);
    expect(place.hitTestable(), findsOneWidget);
    expect(t.widget<TranscriptView>(find.byType(TranscriptView)).agent.id, 'b');
    await snap(t, 'find-place');
    await t.pump(const Duration(seconds: 3));
  });

  testWidgets('a place that is gone is said, and one that was left is not', (t) async {
    final s = await shell(t)
      ..found = Searched([said('s9', 'Net', 'Reviewer', 'the retry', item: 'none')]);
    Future<void> go() async {
      await type(t, 'waits');
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await t.pump();
      s.current!.apply(pages()[0]);
      s.show();
      await t.pump();
    }

    final gone = find.textContaining('is not there any more');
    await go();
    await t.pump(const Duration(seconds: 16));
    await t.pump();
    expect(gone, findsOneWidget);
    await t.pump(const Duration(seconds: 16));
    expect(gone, findsNothing);
    await chord(t, [ctrl, LogicalKeyboardKey.keyK]);
    await t.pump();
    await go();
    await s.open('s1');
    await t.pump(const Duration(seconds: 16));
    await t.pump();
    expect(gone, findsNothing);
  });
}
