import 'dart:async';

import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/shell/settings.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/shell/waiting.dart';
import 'package:axiom/transcript/transcript_view.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled, working;
import 'shot.dart';

/// What is said to an agent that is at work: it waits in sight, and can be changed until it is heard.
void main() {
  late SessionModel m;
  late ValueNotifier<Prefs> prefs;
  void tell(List<Body> all) =>
      m.apply([for (final (i, b) in all.indexed) Event(m.seq + i + 1, 0, b)]);
  void say(String id, String text, {bool after = false, String by = ''}) => tell([
    ItemStarted(id, 'r', 'a', ItemKind.prompt, by, null),
    ItemEnded(id, Outcome.completed, text, null),
    PromptWaits('a', id, after: after),
  ]);

  Future<Asked> shell(
    WidgetTester t, {
    Prefs as = const Prefs(),
    AxTheme theme = const AxTheme(),
    Size size = const Size(1100, 760),
    double textScale = 1,
  }) async {
    m = working();
    final s = Asked()
      ..current = m
      ..connections = const [key];
    addTearDown(s.dispose);
    prefs = ValueNotifier(as);
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(prefs, child: Shell(s)),
      size: size,
      dpr: 1,
      theme: theme,
      textScale: textScale,
    );
    await settled(t);
    return s;
  }

  final box = find.descendant(
    of: find.byWidgetPredicate((w) => w is TranscriptView == false && w is WidgetsApp),
    matching: find.byType(EditableText),
  );
  String draft(WidgetTester t) => t.widget<EditableText>(box.last).controller.text;
  Future<void> write(WidgetTester t, String s) async {
    await t.enterText(box.last, s);
    await t.pump();
  }

  Future<void> press(WidgetTester t, String label, {int at = 0}) async {
    await t.tap(find.widgetWithText(AxButton, label).at(at));
    await settled(t);
  }

  Future<void> enter(WidgetTester t, {bool control = false, bool shift = false}) async {
    if (control) await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    if (shift) await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    if (shift) await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    if (control) await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settled(t);
  }

  List<List<Object?>> done(Asked s) => [
    for (final c in s.calls)
      if (const ['prompt', 'take', 'now'].contains(c.first)) c,
  ];

  testWidgets('what waits stands after everything else and says so, once it has waited', (t) async {
    await shell(t);
    say('w1', 'And keep the old test.');
    await t.pump();
    expect(find.text('And keep the old test.', findRichText: true), findsOneWidget);
    expect(find.text('Waiting'), findsNothing, reason: 'most is heard at once');
    await t.pump(WaitingRows.soon + const Duration(milliseconds: 20));
    expect(find.text('Waiting'), findsOneWidget);
    tell(const [
      ItemStarted('j', 'r', 'a', ItemKind.prose, '', null),
      ItemEnded('j', Outcome.completed, 'The tests pass.', null),
    ]);
    await settled(t);
    double top(String s) => t.getTopLeft(find.text(s, findRichText: true)).dy;
    expect(top('And keep the old test.'), greaterThan(top('The tests pass.')));
    say('w2', 'Then the documentation.', after: true);
    await settled(t);
    expect(find.text('Waiting for the end of its turn'), findsOneWidget);
    expect(find.widgetWithText(AxButton, 'Now'), findsOneWidget);
    await snap(t, 'waiting');
    // Heard: one of the rest, where it was heard.
    tell(const [
      PromptHeard('a', ['w1']),
    ]);
    await settled(t);
    expect(find.text('Waiting'), findsNothing);
    expect(top('And keep the old test.'), greaterThan(top('The tests pass.')));
    expect(find.text('And keep the old test.', findRichText: true), findsOneWidget);
  });

  testWidgets('what was shown as said, and waits all the same, stands once', (t) async {
    await shell(t);
    tell(const [
      ItemStarted('w1', 'r', 'a', ItemKind.prompt, '', null),
      ItemEnded('w1', Outcome.completed, 'And keep the old test.', null),
    ]);
    await settled(t);
    final words = find.text('And keep the old test.', findRichText: true);
    expect(words, findsOneWidget);
    tell(const [PromptWaits('a', 'w1')]);
    await settled(t);
    expect(words, findsOneWidget);
    expect(find.text('Waiting'), findsOneWidget);
    tell(const [
      PromptHeard('a', ['w1']),
    ]);
    await settled(t);
    expect(words, findsOneWidget);
    // It was told, and not taken: it waits again.
    tell(const [PromptWaits('a', 'w1')]);
    await settled(t);
    expect([words, find.text('Waiting')], everyElement(findsOneWidget));
  });

  testWidgets('it is brought back to be changed, and never over what is written', (t) async {
    final s = await shell(t);
    say('w1', 'one');
    say('w2', 'two');
    await settled(t);
    await press(t, 'Edit');
    expect(done(s), [
      ['take', 's', 'a', 'w1'],
    ]);
    tell(const [PromptTaken('a', 'w1')]);
    await settled(t);
    expect(draft(t), 'words of w1');
    expect(t.widget<EditableText>(box.last).focusNode.hasFocus, isTrue);
    expect(find.text('one', findRichText: true), findsNothing);
    // Something is written now.
    expect(find.widgetWithText(AxButton, 'Edit'), findsNothing);
    await press(t, 'Add to draft');
    expect(draft(t), 'words of w1\n\nwords of w2');
    tell(const [PromptTaken('a', 'w2')]);
    // What was removed is brought back by the arrow.
    say('w3', 'three');
    await write(t, '');
    await settled(t);
    await press(t, 'Remove');
    expect(
      [done(s).last, draft(t)],
      [
        ['take', 's', 'a', 'w3'],
        '',
      ],
    );
    tell(const [PromptTaken('a', 'w3')]);
    await settled(t);
    await t.tap(box.last);
    await t.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await t.pump();
    expect(draft(t), 'three');
  });

  testWidgets('Alt and the arrow bring back what was said last', (t) async {
    final s = await shell(t);
    say('w1', 'one');
    say('w2', 'two', by: 'Another');
    await settled(t);
    await t.tap(box.last);
    Future<void> up() async {
      await t.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
      await t.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await t.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
      await settled(t);
    }

    await up();
    expect(done(s), [
      ['take', 's', 'a', 'w1'],
    ], reason: 'another agent\'s words are not a person\'s to take');
    expect(draft(t), 'words of w1');
    await up();
    expect(done(s).length, 1, reason: 'something is written');
  });

  testWidgets('heard meanwhile is no fault; anything else is said', (t) async {
    final s = await shell(t);
    say('w1', 'one');
    await settled(t);
    s.failure = const Failed(1, 'heard', 'the agent has heard it already');
    await press(t, 'Edit');
    expect(find.textContaining('heard it already'), findsNothing);
    expect(draft(t), '');
    s.failure = const Failed(1, 'internal', 'the disk is full');
    await press(t, 'Remove');
    expect(find.textContaining('the disk is full'), findsOneWidget);
    // Asked once, however often it is pressed.
    s
      ..failure = null
      ..gate = Completer();
    final n = done(s).length;
    await press(t, 'Remove');
    await press(t, 'Remove');
    expect(done(s).length, n + 1);
    s.gate!.complete();
    await settled(t);
  });

  testWidgets('many are folded; other agents\' have no keys', (t) async {
    await shell(t);
    for (var i = 1; i <= 5; i++) {
      say('w$i', 'number $i', by: i == 2 ? 'Reviewer' : '');
    }
    await settled(t);
    expect(find.text('Waiting'), findsNWidgets(2));
    expect(find.widgetWithText(AxButton, 'Edit'), findsOneWidget);
    await snap(t, 'waiting-folded');
    await press(t, '3 more waiting');
    expect(find.text('Waiting'), findsNWidgets(5));
    await press(t, 'Show fewer');
    expect(find.text('Waiting'), findsNWidgets(2));
  });

  testWidgets('after a stop nothing goes by itself, and that is said', (t) async {
    for (final (name, theme) in const [
      ('dark', AxTheme()),
      ('light', AxTheme(colors: AxColors.light)),
    ]) {
      final s = await shell(t, theme: theme);
      say('w1', 'Then push it to main.');
      say('w2', 'And tell the others.', after: true);
      tell(const [RunEnded('r', Outcome.cancelled, null)]);
      await settled(t);
      expect(find.text('Not heard yet'), findsNWidgets(2));
      expect(find.text('They go with your next message'), findsOneWidget);
      await snap(t, 'waiting-stopped-$name');
      await press(t, 'Say them now');
      expect(done(s).last, ['now', 's', 'a', 'w2']);
      tell(const [PromptTaken('a', 'w2')]);
      await settled(t);
      expect(find.text('Goes with your next message'), findsOneWidget);
      expect(find.widgetWithText(AxButton, 'Say it now'), findsOneWidget);
    }
  });

  testWidgets('now, or after its turn: by the setting, and the other with a key', (t) async {
    final s = await shell(t);
    expect(find.text('Message Lead. Heard as soon as it can be'), findsWidgets);
    await write(t, 'one');
    await enter(t);
    await write(t, 'two');
    await enter(t, control: true);
    prefs.value = const Prefs(afterTurn: true);
    await settled(t);
    expect(find.text('Message Lead. Heard after this turn'), findsWidgets);
    await write(t, 'three');
    expect(find.bySemanticsLabel('Queue'), findsOneWidget);
    await enter(t);
    await write(t, 'four');
    await enter(t, control: true);
    // Where Enter begins a line, Shift tells the two apart.
    prefs.value = const Prefs(enterSends: false);
    await settled(t);
    await write(t, 'five');
    await enter(t, control: true);
    await write(t, 'six');
    await enter(t, control: true, shift: true);
    expect(done(s), [
      ['prompt', 's', 'a', 'one'],
      ['prompt', 's', 'a', 'two', 'after'],
      ['prompt', 's', 'a', 'three', 'after'],
      ['prompt', 's', 'a', 'four'],
      ['prompt', 's', 'a', 'five'],
      ['prompt', 's', 'a', 'six', 'after'],
    ]);
  });

  testWidgets('what its harness can hear is said truly', (t) async {
    final s = await shell(t);
    for (final (how, words, key) in const [
      (Hears.now, 'Heard while it works', 'Send'),
      (Hears.decides, 'It decides when it hears it', 'Send'),
      (Hears.after, 'Heard after this turn', 'Queue'),
    ]) {
      await write(t, '');
      tell([AgentHears('a', how)]);
      await settled(t);
      expect(find.text('Message Lead. $words'), findsWidgets);
      await write(t, 'x');
      expect(find.bySemanticsLabel(key), findsOneWidget);
    }
    // One that takes one thing at a time has no other way.
    await enter(t, control: true);
    expect(done(s).last, ['prompt', 's', 'a', 'x']);
    say('w1', 'one', after: true);
    await settled(t);
    expect(find.text('Waiting for the end of its turn'), findsOneWidget);
    expect(find.widgetWithText(AxButton, 'Now'), findsNothing);
  });

  testWidgets('a long one, large text and a narrow window', (t) async {
    await shell(t, size: const Size(620, 760), textScale: 1.5);
    say('w1', [for (var i = 0; i < 40; i++) 'Paragraph $i.'].join('\n\n'), after: true);
    await settled(t);
    expect(find.text('The rest is shown once it is heard'), findsOneWidget);
    await snap(t, 'waiting-narrow');
  });

  testWidgets('it is a setting', (t) async {
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(
        prefs,
        child: Builder(
          builder: (context) =>
              ColoredBox(color: Ax.of(context).colors.chassis.fill, child: const SettingsPage()),
        ),
      ),
      size: const Size(800, 900),
    );
    await settled(t);
    await snap(t, 'waiting-settings');
    await t.tap(find.bySemanticsLabel('While an agent works: Say it now'));
    await settled(t);
    await t.tap(find.text('After its turn').last);
    await settled(t);
    expect(prefs.value.afterTurn, isTrue);
    expect(Prefs.decode(prefs.value.encode()), prefs.value);
  });
}
