import 'dart:math';

import 'package:axiom/host/filled.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/patterns/beside.dart';
import 'package:axiom/patterns/composer.dart';
import 'package:axiom/patterns/session_panel.dart';
import 'package:axiom/shell/find.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/transcript/asked.dart';
import 'package:axiom/transcript/transcript_view.dart';
import 'package:axiom/ui/commands.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/surface.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../agents_test.dart' show Asked, key, settled, x;
import '../keys_test.dart' show chord, ctrl, shift;
import '../shot.dart';
import 'taking_test.dart' show session;

/// [n] prompts, each with an answer longer than the window.
SessionModel talk(int n) => session([
  for (var i = 1; i <= n; i++) ...[
    (ItemKind.prompt, i == 2 ? 'Reviewer' : '', 'Prompt number $i\nand more of it'),
    (ItemKind.prose, '', 'Answer $i.\n\n${'Between.\n\n' * 60}'),
  ],
]);

void main() {
  final commands = Commands();
  Future<TranscriptViewState> show(WidgetTester t, SessionModel m) async {
    await mount(
      t,
      AxCanvas(child: CommandScope(commands, child: TranscriptView(m.agents['a']!))),
      size: const Size(900, 600),
    );
    return t.state(find.byType(TranscriptView));
  }

  Future<void> go(WidgetTester t, Command c) async {
    expect(commands.run(c), isTrue);
    await t.pump();
    await t.pump();
  }

  Future<void> before(WidgetTester t) => go(t, Command.askedBefore);
  Future<void> next(WidgetTester t) => go(t, Command.askedNext);
  double top(WidgetTester t, int n) =>
      t.getTopLeft(find.textContaining('Prompt number $n', findRichText: true)).dy;
  void at(WidgetTester t, int n, int of) {
    expect(top(t, n), inInclusiveRange(10, 110), reason: 'prompt $n stands at the top');
    expect(find.bySemanticsLabel('Prompt $n of $of'), findsOneWidget);
  }

  testWidgets('back from the end one by one, forward again, and past the newest is the end', (
    t,
  ) async {
    final sem = t.ensureSemantics();
    final v = await show(t, talk(4));
    await before(t);
    at(t, 4, 4);
    await snap(t, 'asked');
    await before(t);
    at(t, 3, 4);
    await before(t);
    at(t, 2, 4);
    await before(t);
    await before(t);
    at(t, 1, 4);
    await before(t);
    at(t, 1, 4);
    for (final n in [2, 3, 4]) {
      await next(t);
      at(t, n, 4);
    }
    await next(t);
    expect(v.scroll.position.pixels, v.scroll.position.maxScrollExtent);
    expect(find.textContaining('Prompt number 4', findRichText: true).hitTestable(), findsNothing);
    // From where one has gone by hand: what stands before it and after it.
    await before(t);
    v.scroll.jumpTo(v.scroll.position.pixels - 900);
    await t.pump();
    await before(t);
    at(t, 3, 4);
    v.scroll.jumpTo(v.scroll.position.pixels - 900);
    await t.pump();
    await next(t);
    at(t, 3, 4);
    // One that is cut off above is gone back to first.
    v.scroll.jumpTo(v.scroll.position.pixels + 80);
    await t.pump();
    await before(t);
    at(t, 3, 4);
    sem.dispose();
  });

  testWidgets('it is marked for a moment', (t) async {
    await show(t, talk(3));
    int marked() => t
        .widgetList<Surface>(find.byType(Surface))
        .where((w) => identical(w.spec, AxColors.dark.slab))
        .length;
    expect(marked(), 0);
    await before(t);
    expect(marked(), 1);
    await t.pump(AxMotion.pointed);
    await t.pump();
    expect(marked(), 0);
  });

  testWidgets('a long one is marked as a whole', (t) async {
    await show(t, session([(ItemKind.prompt, '', 'One.\n\n```\ncode\n```\n\nTwo.\n\nThree.')]));
    int of(SurfaceSpec s) => find
        .byWidgetPredicate(
          (w) =>
              w is DecoratedBox &&
              w.decoration is BoxDecoration &&
              (w.decoration as BoxDecoration).color == s.fill,
        )
        .evaluate()
        .length;
    final parts = of(AxColors.dark.plate);
    expect(parts, greaterThan(1));
    await before(t);
    expect((of(AxColors.dark.plate), of(AxColors.dark.slab)), (0, parts));
  });

  testWidgets('short, all in sight: one after the other all the same', (t) async {
    final sem = t.ensureSemantics();
    final m = session([
      for (var i = 1; i <= 3; i++) ...[
        (ItemKind.prompt, '', 'Prompt number $i'),
        (ItemKind.prose, '', 'Yes.'),
      ],
    ]);
    final v = await show(t, m);
    for (final n in [3, 2, 1, 1]) {
      await before(t);
      expect(find.bySemanticsLabel('Prompt $n of 3'), findsOneWidget);
    }
    for (final n in [2, 3]) {
      await next(t);
      expect(find.bySemanticsLabel('Prompt $n of 3'), findsOneWidget);
    }
    // Back at the end it begins with the newest again.
    await before(t);
    v.toEnd();
    await t.pump();
    await before(t);
    expect(find.bySemanticsLabel('Prompt 3 of 3'), findsOneWidget);
    sem.dispose();
  });

  testWidgets('without any, nothing moves', (t) async {
    final v = await show(t, session([(ItemKind.prose, '', 'Hello.\n\n' * 200)]));
    final was = v.scroll.position.pixels;
    await before(t);
    await next(t);
    expect(v.scroll.position.pixels, was);
  });

  testWidgets('while it is being written, the end is not followed until one is back there', (
    t,
  ) async {
    final m = talk(2);
    final v = await show(t, m);
    var n = 1000;
    Event e(Body b) => Event(++n, n, b);
    m.apply([e(const ItemStarted('z', 'r', 'a', ItemKind.prose, '', null))]);
    Future<void> more() async {
      m.apply([e(ItemDelta('z', 'More words.\n\n' * 20))]);
      await t.pump();
      await t.pump();
    }

    await more();
    await before(t);
    final y = top(t, 2);
    await more();
    await more();
    expect(top(t, 2), y, reason: 'what is read stays where it is');
    await next(t);
    await more();
    expect(v.scroll.position.pixels, v.scroll.position.maxScrollExtent);
  });

  testWidgets('in fifty thousand blocks it takes no longer than a few frames', (t) async {
    final m = session([
      for (var i = 1; i <= 100; i++) ...[
        (ItemKind.prompt, '', 'Prompt number $i'),
        (ItemKind.prose, '', 'An ordinary paragraph.\n\n' * 500),
      ],
    ]);
    final v = await show(t, m);
    expect(m.agents['a']!.items, hasLength(200));
    await before(t);
    // What it costs to know where to go, and not what a test's machine takes to draw.
    // The best of them: the others may have waited for something else that runs.
    final took = <int>[];
    for (var i = 0; i < 20; i++) {
      final w = Stopwatch()..start();
      v.prompt(-1);
      took.add(w.elapsedMicroseconds);
    }
    expect(took.reduce(min), lessThan(16000), reason: '$took');
    await t.pump();
    await t.pump();
    expect(find.textContaining('Prompt number', findRichText: true), findsWidgets);
    expect(find.textContaining('An ordinary').evaluate().length, lessThan(200));
  });

  test('a prompt is known by its first line, spelled out', () {
    final esc = String.fromCharCode(0x202E);
    final m = session([
      (ItemKind.prompt, '', '\n  \nFix ${esc}it\nplease'),
      (ItemKind.prompt, '', 'x' * 5000),
      (ItemKind.prompt, '', ' \n'),
      (ItemKind.prose, '', 'no prompt'),
    ]);
    final all = promptsOf(m.agents['a']!);
    expect(all, hasLength(2), reason: 'one without words is nowhere to go to');
    expect(promptLine(all[0]), r'Fix \u{202E}it');
    expect(promptLine(all[1]).length, lessThanOrEqualTo(121));
    expect(promptsIn(TranscriptRows(m.agents['a']!).rows).map((a) => a.$1), all);
  });

  group('in the window', () {
    Future<Asked> shell(WidgetTester t) async {
      var n = 0;
      Event e(Body b) => Event(++n, n, b);
      final m = SessionModel('s')
        ..apply([
          e(const SessionCreated('Fix the cache', '/w')),
          e(const AgentAdded('a', 'Lead', x, null, access: Access.ask)),
          for (var i = 1; i <= 3; i++) ...[
            e(ItemStarted('p$i', 'r', 'a', ItemKind.prompt, i == 2 ? 'Reviewer' : '', null)),
            e(ItemEnded('p$i', Outcome.completed, 'Prompt number $i\nmore', null)),
            e(ItemStarted('i$i', 'r', 'a', ItemKind.prose, '', null)),
            e(ItemEnded('i$i', Outcome.completed, 'Between.\n\n' * 80, null)),
          ],
          e(const AgentStateChanged('a', AgentPhase.done)),
        ]);
      final s = Asked()
        ..current = m
        ..connections = const [key];
      addTearDown(s.dispose);
      await mount(t, Shell(s), size: const Size(1100, 800));
      await settled(t);
      return s;
    }

    final box = find.descendant(of: find.byType(Composer), matching: find.byType(EditableText));
    bool seen(WidgetTester t, int n) => find
        .textContaining('Prompt number $n', findRichText: true)
        .hitTestable()
        .evaluate()
        .isNotEmpty;

    testWidgets('the keys are the window\'s from an empty composer, and its own with words in it', (
      t,
    ) async {
      await shell(t);
      await t.tap(box);
      await settled(t);
      await chord(t, [ctrl, shift, LogicalKeyboardKey.arrowUp]);
      expect(seen(t, 3), isTrue);
      await chord(t, [ctrl, shift, LogicalKeyboardKey.arrowUp]);
      expect(seen(t, 2), isTrue);
      await t.enterText(box, 'some words');
      await settled(t);
      await chord(t, [ctrl, shift, LogicalKeyboardKey.arrowUp]);
      expect(seen(t, 1), isFalse, reason: 'there it selects');
      expect(seen(t, 2), isTrue);
    });

    testWidgets('of very many the newest are listed', (t) async {
      final s = await shell(t);
      s.current!.apply([
        for (var i = 4; i <= 600; i++) ...[
          Event(i * 2 + 100, 0, ItemStarted('p$i', 'r', 'a', ItemKind.prompt, '', null)),
          Event(i * 2 + 101, 0, ItemEnded('p$i', Outcome.completed, 'Prompt number $i', null)),
        ],
      ]);
      await settled(t);
      await chord(t, [ctrl, LogicalKeyboardKey.keyK]);
      await t.enterText(
        find.descendant(of: find.byType(SearchBox), matching: find.byType(EditableText)),
        'prompts in',
      );
      await settled(t);
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      final all = t.widget<SearchBox>(find.byType(SearchBox)).all;
      expect((all.length, all.first.keys, all.last.keys), (500, '600 of 600', '101 of 600'));
    });

    testWidgets('they are listed in the search, newest first, and gone to', (t) async {
      final s = await shell(t);
      await chord(t, [ctrl, LogicalKeyboardKey.keyK]);
      final field = find.descendant(
        of: find.byType(SearchBox),
        matching: find.byType(EditableText),
      );
      await t.enterText(field, 'prompts');
      await settled(t);
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      expect(find.byType(SearchBox), findsOneWidget);
      expect(
        [for (final f in t.widget<SearchBox>(find.byType(SearchBox)).all) (f.label, f.detail)],
        [('Prompt number 3', null), ('Prompt number 2', 'Reviewer'), ('Prompt number 1', null)],
      );
      expect(
        t.widget<AxField>(find.byType(AxField).last).placeholder,
        'Search the prompts of this conversation',
      );
      await snap(t, 'asked-list');
      await t.enterText(field, 'number 1');
      await settled(t);
      expect(find.text('1 of 3'), findsOneWidget);
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      expect(find.byType(SearchBox), findsNothing);
      expect(seen(t, 1), isTrue);
      // The next time it is the search again.
      await chord(t, [ctrl, LogicalKeyboardKey.keyK]);
      expect(find.textContaining('Prompts in this conversation'), findsOneWidget);
      // Also after something from outside has taken the list away.
      await t.enterText(field, 'prompts in');
      await settled(t);
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      s.onFilled!('/w', const Filled('Words'));
      await settled(t);
      expect(find.byType(SearchBox), findsNothing);
      await t.tap(find.widgetWithText(NavRow, 'Search'));
      await settled(t);
      expect(find.textContaining('Prompts in this conversation'), findsOneWidget);
      // From another page the conversation comes back with it.
      await t.sendKeyEvent(LogicalKeyboardKey.escape);
      await settled(t);
      await chord(t, [ctrl, LogicalKeyboardKey.comma]);
      expect(find.byType(TranscriptView), findsNothing);
      await chord(t, [ctrl, LogicalKeyboardKey.keyK]);
      await t.enterText(field, 'prompts in');
      await settled(t);
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      await t.enterText(field, 'number 2');
      await settled(t);
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      expect(seen(t, 2), isTrue);
    });
  });
}
