import 'dart:ui' show CheckedState;

import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/patterns/ask_card.dart';
import 'package:axiom/patterns/transcript_parts.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/status.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'shot.dart';

/// Says what it was told, and answers as it is set to. Through the real host: `tests/questions.rs`.
class Told extends HostStore {
  Told() : super(paths: HostPaths('/nonexistent'), binary: null, spawn: false) {
    phase = HostPhase.connected;
  }
  final calls = <List<Object?>>[];
  Object? failure;

  @override
  Future<void> reply(String session, QuestionOpened q, List<Pick> said) async {
    calls.add([
      'reply',
      q.question,
      for (final p in said) [p.id, ...p.options, ?p.words],
    ]);
    if (failure case final f?) throw f;
  }

  @override
  Future<void> dismiss(String session, QuestionOpened q) async =>
      calls.add(['dismiss', q.question]);
  @override
  Future<void> answer(String session, RequestOpened r, Answer a, {String? words}) async =>
      calls.add(['answer', r.request, a]);
  @override
  Future<void> prompt(
    String session,
    String agent,
    String text, {
    String? key,
    bool after = false,
  }) async => calls.add(['say', text]);
}

const store = Ask(
  '1',
  'Where should refresh tokens be kept?',
  head: 'Storage',
  options: [
    AskOption('1', 'In the database', detail: 'Survives a restart; one more table to migrate.'),
    AskOption('2', 'In Redis', detail: 'Fast, and lost when it is flushed.'),
    AskOption('3', 'In memory only'),
  ],
);
const which = Ask(
  '2',
  'Which of these should change with it?',
  head: 'Scope',
  many: true,
  options: [
    AskOption('1', 'The tests of the session store'),
    AskOption('2', 'The page about signing in'),
    AskOption('3', 'The metrics'),
  ],
);
const free = Ask('1', 'What is the flag to be called?');

const x = Execution(harness: 'codex', model: 'gpt-5.6');

SessionModel session(List<Body> more) {
  var n = 0;
  Event e(Body b) => Event(++n, n, b);
  return SessionModel('s')..apply([
    e(const SessionCreated('Double token rotation', '/w')),
    e(const AgentAdded('a', 'Lead', x, null, access: Access.ask)),
    e(const AgentAdded('b', 'Reviewer', x, 'a', access: Access.read)),
    e(const RunStarted('r', 'a')),
    e(const AgentStateChanged('a', AgentPhase.running)),
    e(const ItemStarted('p', 'r', 'a', ItemKind.prompt, '', null)),
    e(const ItemEnded('p', Outcome.completed, 'Make rotation single-flight.', null)),
    e(const ItemStarted('i', 'r', 'a', ItemKind.prose, '', null)),
    e(
      const ItemEnded(
        'i',
        Outcome.completed,
        'The check happens before the lock is held. Before I move it I need to know where the tokens '
            'live.',
        null,
      ),
    ),
    for (final b in more) e(b),
  ]);
}

const both = QuestionOpened('w', 'a', [store, which], digest: 'd', run: 'r');
const asking = AgentStateChanged('a', AgentPhase.asking);

Future<Told> shell(
  WidgetTester t,
  List<Body> more, {
  Size size = const Size(1100, 760),
  AxTheme theme = const AxTheme(),
  double textScale = 1,
}) async {
  final s = Told()..current = session(more);
  addTearDown(s.dispose);
  await mount(t, Shell(s), size: size, theme: theme, textScale: textScale);
  await t.pump(AxMotion.settle);
  return s;
}

Future<void> press(WidgetTester t, String label) async {
  final key = find.widgetWithText(AxButton, label);
  await t.tap(key.evaluate().isEmpty ? find.bySemanticsLabel(label) : key);
  await t.pump();
  await t.pump(AxMotion.settle);
}

Future<void> key(WidgetTester t, LogicalKeyboardKey k, {String? character}) async {
  await t.sendKeyEvent(k, character: character);
  await t.pump();
  await t.pump(AxMotion.settle);
}

bool checked(WidgetTester t, Pattern label) =>
    t.getSemantics(find.bySemanticsLabel(label)).flagsCollection.isChecked == CheckedState.isTrue;

AxButton button(WidgetTester t, String label) =>
    t.widget<AxButton>(find.widgetWithText(AxButton, label));

void main() {
  testWidgets('one thing at a time, and all of it is answered at once', (t) async {
    final s = await shell(t, const [asking, both]);
    expect(find.text('Lead wants to know'), findsOneWidget);
    expect(find.text('1 of 2'), findsOneWidget);
    expect(find.text('Which of these should change with it?'), findsNothing);
    expect(button(t, 'Next').onPressed, isNull, reason: 'nothing is chosen');
    await snap(t, 'ask');
    await press(t, 'In Redis: Fast, and lost when it is flushed.');
    await press(t, 'In memory only');
    expect(checked(t, RegExp('^In Redis')), isFalse, reason: 'one of them');
    expect(checked(t, 'In memory only'), isTrue);
    await press(t, 'Next');
    expect(find.text('2 of 2'), findsOneWidget);
    expect(s.calls, isEmpty, reason: 'not before the last');
    await press(t, 'The metrics');
    await press(t, 'The tests of the session store');
    await t.enterText(find.bySemanticsLabel('Answer in your own words'), 'and the changelog');
    await t.pump();
    await snap(t, 'ask-many');
    await press(t, 'Back');
    expect(checked(t, 'In memory only'), isTrue, reason: 'it is kept');
    await press(t, 'Next');
    await press(t, 'Answer');
    expect(s.calls, [
      [
        'reply',
        'w',
        ['1', '3'],
        ['2', '1', '3', 'and the changelog'],
      ],
    ]);
    // Answered, it is not answered again; what was said stays in the conversation.
    expect(find.byType(AskCard), findsNothing);
    s.current!.apply(const [
      Event(
        90,
        90,
        QuestionClosed('w', Put.answered, [
          Pick('1', options: ['3']),
          Pick('2', options: ['1', '3'], words: 'and the changelog'),
        ]),
      ),
      Event(91, 91, AgentStateChanged('a', AgentPhase.running)),
    ]);
    await t.pump();
    await t.pump(AxMotion.settle);
    expect(find.textContaining('It asked, and you answered.'), findsOneWidget);
    expect(find.textContaining('In memory only'), findsOneWidget);
    await snap(t, 'ask-answered');
  });

  testWidgets('it is no request: nothing in it allows, and a request comes first', (t) async {
    final s = await shell(t, const [asking, both]);
    expect(find.byType(RequestBar), findsNothing);
    expect(find.textContaining('Allow'), findsNothing);
    expect(find.descendant(of: find.byType(AskCard), matching: find.byType(AxLamp)), findsNothing);
    s.current!.apply(const [
      Event(
        90,
        90,
        RequestOpened('q', 'a', 'asks to run', 'rm -r build', 'here', Answerable.live, digest: 'e'),
      ),
    ]);
    await t.pump();
    await t.pump(AxMotion.settle);
    expect(find.byType(RequestBar), findsOneWidget);
    expect(find.byType(AskCard), findsNothing);
    await press(t, 'Allow once');
    expect(s.calls, [
      ['answer', 'q', Answer.once],
    ]);
    expect(find.byType(AskCard), findsOneWidget);
  });

  testWidgets('by the keyboard alone', (t) async {
    final s = await shell(t, const [asking, both]);
    // From where it is written, which keeps the keyboard until its person moves it.
    final composer = find.byWidgetPredicate(
      (w) => w is EditableText && w.controller.text.isEmpty && w.maxLines != 1,
    );
    await t.tap(composer);
    await t.pump();
    s.current!.apply(const [
      Event(90, 90, QuestionOpened('w2', 'a', [free], digest: 'd2')),
    ]);
    await t.pump();
    expect(t.widget<EditableText>(composer).focusNode.hasFocus, isTrue);
    expect(find.text('1 more waiting'), findsOneWidget);
    await t.tap(find.bySemanticsLabel(RegExp('^In Redis')));
    await t.pump();
    final option = find.bySemanticsLabel(RegExp('^In the database'));
    Focus.of(t.element(find.descendant(of: option, matching: find.byType(AskTick)).first))
        .requestFocus();
    await t.pump();
    await key(t, LogicalKeyboardKey.digit3, character: '3');
    expect(checked(t, 'In memory only'), isTrue);
    await key(t, LogicalKeyboardKey.arrowUp);
    await key(t, LogicalKeyboardKey.space, character: ' ');
    expect(checked(t, RegExp('^In Redis')), isTrue);
    await key(t, LogicalKeyboardKey.enter);
    expect(find.text('2 of 2'), findsOneWidget, reason: 'Enter goes on');
    await key(t, LogicalKeyboardKey.digit1, character: '1');
    await key(t, LogicalKeyboardKey.digit2, character: '2');
    await key(t, LogicalKeyboardKey.digit1, character: '1');
    await key(t, LogicalKeyboardKey.enter);
    expect(s.calls, [
      [
        'reply',
        'w',
        ['1', '2'],
        ['2', '2'],
      ],
    ]);
    // The next: only own words. A digit there is a digit.
    expect(find.text('What is the flag to be called?'), findsOneWidget);
    final field = find.descendant(of: find.byType(AskCard), matching: find.byType(EditableText));
    await t.enterText(field, 'v2');
    await t.pump();
    await key(t, LogicalKeyboardKey.enter);
    expect(s.calls.last, [
      'reply',
      'w2',
      ['1', 'v2'],
    ]);
  });

  testWidgets('own words are the answer in place of an option, or beside several', (t) async {
    final s = await shell(t, const [
      asking,
      QuestionOpened('w', 'a', [store], digest: 'd'),
    ]);
    await press(t, 'In memory only');
    await t.enterText(find.bySemanticsLabel('Answer in your own words'), 'On paper');
    await t.pump();
    expect(checked(t, 'In memory only'), isFalse);
    expect(checked(t, 'Your own words'), isTrue);
    await press(t, 'In memory only');
    expect(checked(t, 'Your own words'), isFalse, reason: 'written, and not chosen');
    await press(t, 'Your own words');
    await press(t, 'Answer');
    expect(s.calls, [
      [
        'reply',
        'w',
        ['1', 'On paper'],
      ],
    ]);
  });

  testWidgets('put away, or no longer waited for', (t) async {
    final s = await shell(t, const [asking, both]);
    await press(t, 'Dismiss');
    expect(s.calls, [
      ['dismiss', 'w'],
    ]);
    expect(find.byType(AskCard), findsNothing);
    s.current!.apply(const [
      Event(90, 90, QuestionClosed('w', Put.dismissed)),
      Event(91, 91, QuestionOpened('v', 'a', [store], digest: 'd')),
    ]);
    await t.pump();
    await t.pump(AxMotion.settle);
    expect(find.textContaining('It asked, and you did not answer.'), findsOneWidget);
    // The host has it no longer: what was chosen can be said in words.
    await press(t, 'In memory only');
    s.failure = const Failed(1, 'not_found', 'this question is not open any more');
    await press(t, 'Answer');
    expect(find.textContaining('It no longer waits for this answer.'), findsOneWidget);
    final said = 'Where should refresh tokens be kept?\nIn memory only';
    bool written(Widget w) => w is EditableText && w.controller.text == said;
    expect(find.byWidgetPredicate(written), findsOneWidget);
    await snap(t, 'ask-too-late');
    // The same if it goes while it is being answered; and nothing is said of one not begun.
    s
      ..failure = null
      ..current!.apply(const [
        Event(92, 92, QuestionClosed('v', Put.expired)),
        Event(93, 93, QuestionOpened('u', 'a', [free], digest: 'd')),
      ]);
    await t.pump();
    await t.enterText(
      find.descendant(of: find.byType(AskCard), matching: find.byType(EditableText)),
      'rotate',
    );
    await t.pump();
    s.current!.apply(const [Event(94, 94, QuestionClosed('u', Put.expired))]);
    await t.pump();
    await t.pump();
    bool joined(Widget w) =>
        w is EditableText && w.controller.text == '$said\n\nWhat is the flag to be called?\nrotate';
    expect(find.byWidgetPredicate(joined), findsOneWidget);
    s.current!.apply(const [
      Event(95, 95, QuestionOpened('t', 'a', [free], digest: 'd')),
      Event(96, 96, QuestionClosed('t', Put.expired)),
    ]);
    await t.pump();
    await t.pump();
    expect(s.calls.length, 2);
  });

  testWidgets('taken by the host, and not heard after all: it can be said in words', (t) async {
    const one = QuestionOpened('w', 'a', [store], digest: 'd');
    const said = [
      Pick('1', options: ['3']),
    ];
    const words = 'Where should refresh tokens be kept?\nIn memory only';
    bool written(Widget w) => w is EditableText && w.controller.text == words;
    final s = await shell(t, const [asking, one]);
    await press(t, 'In memory only');
    await press(t, 'Answer');
    expect(s.calls, hasLength(1));
    expect(find.byType(AskCard), findsNothing);
    expect(find.byWidgetPredicate(written), findsNothing);
    // Its program stopped waiting this moment.
    s.current!.apply(const [Event(90, 90, QuestionClosed('w', Put.expired, said))]);
    await t.pump();
    await t.pump();
    expect(find.byWidgetPredicate(written), findsOneWidget);
    expect(find.textContaining('It no longer waits for this answer.'), findsOneWidget);
    expect(find.textContaining('your answer came too late.\n$words'), findsOneWidget);
    // Said by one window, it is no concern of another that had begun to answer.
    s.current!.apply(const [
      Event(91, 91, QuestionOpened('v', 'a', [store], digest: 'd')),
    ]);
    await t.pump();
    await t.pump(AxMotion.settle);
    await press(t, 'In memory only');
    s.current!.apply(const [Event(92, 92, QuestionClosed('v', Put.answered, said))]);
    await t.pump();
    await t.pump();
    expect(find.byWidgetPredicate(written), findsOneWidget);
  });

  testWidgets('what hides in it does not get into what is written', (t) async {
    const asked = Ask('1', 'Is it\u202E safe?', options: [AskOption('1', 'yes\u200B')]);
    final s = await shell(t, const [
      asking,
      QuestionOpened('w', 'a', [asked], digest: 'd'),
    ]);
    await press(t, r'yes\u{200B}');
    s.current!.apply(const [Event(90, 90, QuestionClosed('w', Put.expired))]);
    await t.pump();
    await t.pump();
    const words =
        r'Is it\u{202E} safe?'
        '\n'
        r'yes\u{200B}';
    bool written(Widget w) => w is EditableText && w.controller.text == words;
    expect(find.byWidgetPredicate(written), findsOneWidget);
  });

  testWidgets('what the host refuses is said, and it can be answered again', (t) async {
    final s = await shell(t, const [
      asking,
      QuestionOpened('w', 'a', [store], digest: 'd'),
    ]);
    s.failure = const Failed(1, 'bad_request', 'what was shown is not what is asked');
    await press(t, 'In memory only');
    await press(t, 'Answer');
    expect(find.textContaining('what was shown is not what is asked'), findsOneWidget);
    expect(find.byType(AskCard), findsOneWidget);
    expect(checked(t, 'In memory only'), isTrue);
  });

  testWidgets('of another agent it is only pointed to, and it waits in the list', (t) async {
    final s = await shell(t, const [
      QuestionOpened('w', 'b', [store], digest: 'd'),
      AgentStateChanged('b', AgentPhase.asking),
    ]);
    expect(find.byType(AskCard), findsNothing);
    expect(find.text('Reviewer is waiting for you'), findsOneWidget);
    expect(find.text('Wants to know something'), findsOneWidget);
    s
      ..needs = const [
        Waits(
          's',
          'Double token rotation',
          'b',
          'Reviewer',
          '',
          'wants to know',
          'Where should refresh tokens be kept?',
          1,
          need: Need.question,
          question: 'w',
        ),
      ]
      ..notifyListeners();
    await t.pump();
    expect(find.text('Reviewer wants to know'), findsOneWidget);
    await snap(t, 'ask-another');
    await t.tap(find.text('Reviewer wants to know'));
    await t.pump();
    await t.pump(AxMotion.settle);
    expect(find.byType(AskCard), findsOneWidget);
  });

  testWidgets('what hides in it is spelled out, and all of it can be reached', (t) async {
    final long = 'word ' * 400;
    await shell(t, [
      asking,
      QuestionOpened('w', 'a', [
        Ask('1', 'Is it\u202E safe? $long', options: const [AskOption('1', 'yes\u200B')]),
      ], digest: 'd'),
    ], size: const Size(620, 520));
    expect(find.textContaining(r'Is it\u{202E} safe?'), findsOneWidget);
    expect(find.text(r'yes\u{200B}'), findsOneWidget);
    await t.ensureVisible(find.text(r'yes\u{200B}'));
    await t.pump();
    await press(t, r'yes\u{200B}');
    expect(button(t, 'Answer').onPressed, isNotNull);
    await snap(t, 'ask-narrow');
  });

  testWidgets('who else stops with it is said before it is stopped', (t) async {
    const begins = [
      RunStarted('r2', 'b'),
      ItemStarted('p2', 'r2', 'b', ItemKind.prompt, 'Lead', null),
      AgentStateChanged('b', AgentPhase.running),
    ];
    final s = await shell(t, begins);
    expect(find.text('Stops Reviewer too'), findsOneWidget);
    expect(find.bySemanticsLabel('Stop, and Reviewer'), findsOneWidget);
    // One that this one started in turn, and one that its person has set to work.
    s.current!.apply(const [
      Event(90, 90, AgentAdded('c', 'Tester', x, 'b', access: Access.ask)),
      Event(91, 91, RunStarted('r3', 'c')),
      Event(92, 92, ItemStarted('p3', 'r3', 'c', ItemKind.prompt, 'Reviewer', null)),
      Event(93, 93, AgentAdded('d', 'Writer', x, 'a', access: Access.ask)),
      Event(94, 94, RunStarted('r4', 'd')),
      Event(95, 95, ItemStarted('p4', 'r4', 'd', ItemKind.prompt, '', null)),
      Event(96, 96, ItemStarted('p5', 'r4', 'd', ItemKind.prompt, 'Lead', null)),
    ]);
    await t.pump();
    expect(find.text('Stops the 2 it started too'), findsOneWidget);
    await snap(t, 'stops-others');
    s.current!.apply(const [
      Event(97, 97, RunEnded('r3', Outcome.completed, null)),
      Event(98, 98, RunEnded('r2', Outcome.completed, null)),
    ]);
    await t.pump();
    expect(find.textContaining('Stops '), findsNothing);
    expect(find.bySemanticsLabel('Stop'), findsOneWidget);
  });

  testWidgets('with words twice as large, in the smallest window', (t) async {
    final s = await shell(
      t,
      const [
        RunStarted('r2', 'b'),
        ItemStarted('p2', 'r2', 'b', ItemKind.prompt, 'Lead', null),
        AgentStateChanged('b', AgentPhase.running),
        asking,
        both,
        QuestionOpened('w2', 'a', [free], digest: 'd2'),
      ],
      size: const Size(760, 520),
      textScale: 2,
    );
    await snap(t, 'ask-large');
    final card = t.getRect(find.byType(AskCard));
    for (final label in ['Dismiss', 'Next']) {
      final at = t.getRect(find.widgetWithText(AxButton, label));
      expect(card.contains(at.topLeft) && card.contains(at.bottomRight), isTrue, reason: label);
      expect(at.bottom, lessThan(520));
    }
    final tick = find.descendant(
      of: find.bySemanticsLabel(RegExp('^In the database')),
      matching: find.byType(AskTick),
    );
    expect(
      t.getCenter(tick).dy,
      moreOrLessEquals(t.getCenter(find.text('In the database')).dy, epsilon: 1.5),
    );
    // What is asked can be read, and answered.
    await t.ensureVisible(find.text('In memory only'));
    await t.pump();
    await press(t, 'In memory only');
    await press(t, 'Next');
    await t.ensureVisible(find.text('The metrics'));
    await t.pump();
    await press(t, 'The metrics');
    await snap(t, 'ask-large-last');
    await press(t, 'Answer');
    expect(s.calls, hasLength(1));
  });

  testWidgets('light', (t) async {
    await shell(t, const [asking, both], theme: const AxTheme(colors: AxColors.light));
    await press(t, 'In memory only');
    await snap(t, 'ask-light');
  });
}
