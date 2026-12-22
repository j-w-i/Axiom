import 'dart:async';
import 'dart:ui' show PointerDeviceKind;

import 'package:axiom/host/git.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/patterns/models.dart';
import 'package:axiom/patterns/transcript_parts.dart';
import 'package:axiom/shell/branches.dart';
import 'package:axiom/shell/changes.dart';
import 'package:axiom/shell/drafts.dart';
import 'package:axiom/shell/find_in_diff.dart';
import 'package:axiom/shell/folder.dart';
import 'package:axiom/shell/remarks.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/editable.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' hide main;
import 'shot.dart';

Finder field(String l) => find.descendant(
  of: find.byWidgetPredicate(
    (w) => w is AxField && w.label == l || w is AxEditable && w.label == l,
  ),
  matching: find.byType(EditableText),
);

Future<void> press(WidgetTester t, Finder f) async {
  await t.ensureVisible(f);
  await t.tap(f);
  await settled(t);
}

/// The window with a session, and its panel shown over [now].
Future<Asked> changed(
  WidgetTester t,
  Changes now, {
  Size size = const Size(1179, 900),
  SessionModel? session,
  Prefs prefs = const Prefs(),
  void Function(Asked)? set,
}) async {
  final s = Asked()
    ..current = session ?? working()
    ..connections = const [key]
    ..now = now;
  set?.call(s);
  addTearDown(s.dispose);
  final p = ValueNotifier(prefs);
  addTearDown(p.dispose);
  await mount(t, PrefsScope(p, child: Shell(s)), size: size, dpr: 1);
  // Wide enough, it is there by itself.
  if (find.byType(BranchKey).evaluate().isEmpty) {
    await press(t, find.bySemanticsLabel(RegExp('^(Show|Hide) the panel')));
  }
  await settled(t);
  return s;
}

const cache = Changes(
  repository: true,
  branch: 'main',
  files: [Changed('lib/cache.dart', 'changed', digest: 'd1')],
  diff: '--- lib/cache.dart\n+++ lib/cache.dart\n@@ -4,2 +4,2 @@\n a\n-old\n+fresh\n',
  repositories: [''],
  shown: '',
  remote: 'origin',
  upstream: 'origin/main',
  ahead: 0,
  behind: 0,
  defaultBranch: 'main',
);

void main() {
  group('branches', () {
    final day = DateTime.now().millisecondsSinceEpoch ~/ 1000 - 26 * 3600;
    final some = [
      Branch('main', current: true, upstream: 'origin/main', at: day),
      Branch('fix/cache-forgets', at: day - 6 * 86400),
      Branch('origin/main', remote: true, at: day),
      Branch('origin/team/theirs', remote: true, at: day - 86400),
    ];

    testWidgets('are chosen, found and made where the branch is named', (t) async {
      final s = await changed(t, cache, set: (s) => s.branches = some);
      await press(t, find.bySemanticsLabel('Branch: main'));
      await settled(t);
      expect(find.text('fix/cache-forgets'), findsOneWidget);
      expect(find.text('origin/team/theirs'), findsOneWidget);
      // The remote's of one that is here is not another one; what is out cannot be chosen.
      expect(find.text('origin/main'), findsNothing);
      expect(find.text('is out'), findsOneWidget);
      await snap(t, 'branches');
      s.calls.clear();
      await press(t, find.text('origin/team/theirs'));
      expect(s.calls, [
        ['switch', 'origin/team/theirs', ''],
        ['changes', 's'],
      ]);
      expect(find.text('Topic is out.'), findsOneWidget);
      // By the keyboard alone: a word, and Enter.
      await press(t, find.bySemanticsLabel('Branch: main'));
      await t.enterText(field('Find a branch, or name a new one'), 'forgets');
      await settled(t);
      expect(find.text('origin/team/theirs'), findsNothing);
      s.calls.clear();
      await t.testTextInput.receiveAction(TextInputAction.done);
      await settled(t);
      expect(s.calls.first, ['switch', 'fix/cache-forgets', '']);
      // A name nobody has is a new one.
      await press(t, find.bySemanticsLabel('Branch: main'));
      await t.enterText(field('Find a branch, or name a new one'), 'mine/new');
      await settled(t);
      await snap(t, 'branches-new');
      s.calls.clear();
      await press(t, find.bySemanticsLabel('New branch mine/new'));
      expect(s.calls.first, ['switch', 'mine/new', 'new', '']);
      // The remote is asked, and nothing else is done.
      await press(t, find.bySemanticsLabel('Branch: main'));
      s.calls.clear();
      await press(t, find.bySemanticsLabel('Fetch'));
      expect(s.calls.map((c) => c.first), ['fetch', 'changes', 'branches']);
    });

    testWidgets('that would lose what is not committed say so, and where it can go', (t) async {
      final s = await changed(t, cache, set: (s) => s.branches = some);
      s
        ..failsAt = 'switch'
        ..failure = const Failed(
          1,
          'bad_request',
          'what is not committed in lib/cache.dart would be lost: commit it first, on a new branch '
              'if it does not belong here',
        );
      await press(t, find.bySemanticsLabel('Branch: main'));
      s.calls.clear();
      await press(t, find.text('fix/cache-forgets'));
      expect(find.textContaining('would be lost'), findsOneWidget);
      // What is shown is looked at again, also after a failure.
      expect(s.calls.last, ['changes', 's']);
      await snap(t, 'branches-refused');
      await press(t, find.text('Commit them on a new branch'));
      expect(t.widget<EditableText>(field('New branch')).focusNode.hasFocus, isTrue);
    });

    test('a name git would not take is not offered', () {
      for (final ok in ['topic', 'mine/new-1', 'v1.2', '_x']) {
        expect(branchName(ok), isTrue, reason: ok);
      }
      for (final no in [
        '',
        '-f',
        'a b',
        'a..b',
        'a/',
        'x.lock',
        'HEAD',
        'a//b',
        'a/.b',
        'é',
        '.a',
      ]) {
        expect(branchName(no), isFalse, reason: no);
      }
    });

    test('how long ago', () {
      final now = DateTime.fromMillisecondsSinceEpoch(2000000000000);
      expect(
        [
          for (final s in [0, 20, 90, 7200, 200000, 9000000, 90000000])
            ago(s == 0 ? 0 : 2000000000 - s, now),
        ],
        ['', 'now', '1 min', '2 h', '2 d', '3 mo', '2 y'],
      );
    });
  });

  group('comments on lines', () {
    const files = [
      Changed('lib/cache.dart', 'changed', digest: 'd1'),
      Changed('lib/other.dart', 'changed', digest: 'd2'),
    ];
    Changes now(String part, {String digest = 'd1', int from = 10}) => Changes(
      repository: true,
      branch: 'main',
      files: [
        Changed('lib/cache.dart', 'changed', digest: digest),
        files[1],
      ],
      diff:
          '--- lib/cache.dart\n+++ lib/cache.dart\n@@ -$from,3 +$from,4 @@ class Cache {\n   final a;\n'
          '$part   final c;\n@@ -40,1 +41,2 @@\n   far();\n+  away();\n'
          '--- lib/other.dart\n+++ lib/other.dart\n@@ -1 +1 @@\n-x\n+y\n',
    );
    const part = '-  final b;\n+  late final b;\n+  int n = 0;\n';
    Finder number(String n) =>
        find.descendant(of: find.byType(DiffLines).first, matching: find.text(n));
    Future<Asked> opened(WidgetTester t, {Prefs prefs = const Prefs(), Size? size}) async {
      final s = await changed(t, now(part), prefs: prefs, size: size ?? const Size(1179, 900));
      await press(t, find.bySemanticsLabel(RegExp('^lib/cache.dart, changed')));
      return s;
    }

    Draft draftOf(WidgetTester t) => t.widget<ChangesView>(find.byType(ChangesView)).draft;

    testWidgets('are begun along the numbers, with Shift, and go with the message', (t) async {
      final s = await opened(t);
      // Down the numbers with the button held, and over the end of this part of the diff.
      final g = await t.startGesture(
        t.getCenter(number('11').first),
        kind: PointerDeviceKind.mouse,
      );
      await t.pump();
      await g.moveTo(t.getCenter(number('12')));
      await t.pump();
      await g.moveTo(t.getCenter(number('42')));
      await t.pump();
      await g.up();
      await settled(t);
      expect(find.byType(RemarkEditor), findsOneWidget);
      await t.enterText(field('About lines 11 to 13'), 'why late?');
      await settled(t);
      expect(find.text('Goes with your next message.'), findsOneWidget);
      await snap(t, 'remark-range');
      // One line, and with Shift from there on.
      await press(t, number('41'));
      expect(field('About line 41'), findsOneWidget);
      await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await press(t, number('42'));
      await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      expect(field('About line 41'), findsNothing, reason: 'it had no words');
      await t.enterText(field('About lines 41 to 42'), 'too far');
      await settled(t);
      // What is shown over the message, and that it goes with it.
      expect(find.text('2 comments with this message'), findsOneWidget);
      await press(t, find.text('2 comments with this message'));
      await settled(t);
      await snap(t, 'remarks-listed');
      await t.sendKeyEvent(LogicalKeyboardKey.escape);
      await settled(t);
      s.calls.clear();
      await press(t, find.bySemanticsLabel('Queue'));
      expect(
        s.calls.single.last,
        [
          'On lib/cache.dart, lines 11 to 13 (as of d1):',
          '    -   final b;',
          '    +   late final b;',
          '    +   int n = 0;',
          '        final c;',
          'why late?',
          '',
          'On lib/cache.dart, lines 41 to 42 (as of d1):',
          '        far();',
          '    +   away();',
          'too far',
        ].join('\n'),
      );
      await settled(t);
      expect(find.textContaining('with this message'), findsNothing);
      expect(find.byType(RemarkEditor), findsNothing);
    });

    testWidgets('are begun by the keyboard, in one stop for each file', (t) async {
      await opened(t);
      final lines = find.byType(DiffLines).first;
      final node = t
          .widgetList<Focus>(find.descendant(of: lines, matching: find.byType(Focus)))
          .first
          .focusNode!;
      await t.sendKeyEvent(LogicalKeyboardKey.tab);
      node.requestFocus();
      await settled(t);
      Future<void> key(LogicalKeyboardKey k, {bool shift = false}) async {
        if (shift) await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await t.sendKeyEvent(k);
        if (shift) await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        await settled(t);
      }

      String heard() => t.getSemantics(find.bySemanticsLabel('Lines of lib/cache.dart')).value;
      // At the first that has changed.
      await key(LogicalKeyboardKey.arrowDown);
      expect(heard(), 'Line 11, removed,   final b;');
      await key(LogicalKeyboardKey.arrowDown);
      await key(LogicalKeyboardKey.arrowDown, shift: true);
      expect(heard(), 'Lines 11 to 12, added');
      await snap(t, 'remark-keyboard');
      await key(LogicalKeyboardKey.enter);
      expect(t.widget<EditableText>(field('About lines 11 to 12')).focusNode.hasFocus, isTrue);
      // Nothing written: Escape takes it away. With words it is kept.
      await key(LogicalKeyboardKey.escape);
      expect(find.byType(RemarkEditor), findsNothing);
      node.requestFocus();
      await settled(t);
      await key(LogicalKeyboardKey.arrowDown);
      await key(LogicalKeyboardKey.enter);
      await t.enterText(field('About line 11'), 'keep');
      await key(LogicalKeyboardKey.escape);
      expect(find.byType(RemarkEditor), findsOneWidget);
      expect(draftOf(t).remarks.said.single.words.text, 'keep');
    });

    testWidgets('are there again after the panel has shown something else', (t) async {
      final s = await opened(t);
      await press(t, number('12'));
      await t.enterText(field('About line 12'), 'half a thou');
      await settled(t);
      s.contents = const {'lib/other.dart': FileText('lib/other.dart', digest: 'd2', text: 'x\n')};
      await press(t, find.bySemanticsLabel('Read lib/other.dart'));
      expect(find.byType(ChangesView), findsNothing);
      // Reviewed from over the message: the panel goes there.
      await press(t, find.text('1 comment with this message'));
      await press(t, find.text('Review'));
      await settled(t);
      expect(t.widget<EditableText>(field('About line 12')).controller.text, 'half a thou');
      expect(t.widget<EditableText>(field('About line 12')).focusNode.hasFocus, isTrue);
      // So also when the panel is put away.
      final toggle = find.bySemanticsLabel(RegExp('^(Show|Hide) the panel'));
      await press(t, toggle);
      expect(find.byType(RemarkEditor), findsNothing);
      await press(t, toggle);
      expect(t.widget<EditableText>(field('About line 12')).controller.text, 'half a thou');
    });

    testWidgets('follow their lines, or say that they have changed', (t) async {
      final s = await opened(t);
      await press(t, number('12'));
      await t.enterText(field('About line 12'), 'why?');
      // The same lines, somewhere else by now.
      s.now = now(part, digest: 'd3', from: 20);
      await press(t, find.bySemanticsLabel('Refresh'));
      expect(field('About line 22'), findsOneWidget);
      expect(draftOf(t).remarks.all.single.digest, 'd3');
      // They are gone: what was said is not.
      s.now = now('+  other;\n', digest: 'd4');
      await press(t, find.bySemanticsLabel('Refresh'));
      expect(find.textContaining('These lines have changed since'), findsOneWidget);
      await snap(t, 'remark-changed');
      expect(
        draftOf(t).remarks.all.single.text,
        'On lib/cache.dart, line 22 (as of d3; these lines have changed since):\n'
        '    +   int n = 0;\nwhy?',
      );
      // And if they come back, so does it.
      s.now = now(part, digest: 'd1');
      await press(t, find.bySemanticsLabel('Refresh'));
      expect(field('About line 12'), findsOneWidget);
    });

    testWidgets('are read again when their file is not in the list any more', (t) async {
      final s = await opened(t);
      await press(t, number('41'));
      await t.enterText(field('About line 41'), 'too far');
      // It was committed meanwhile.
      s.now = const Changes(repository: true, branch: 'main', repositories: [''], shown: '');
      await t.widget<ChangesView>(find.byType(ChangesView)).changes.look();
      await settled(t);
      FocusManager.instance.primaryFocus?.unfocus();
      await press(t, find.text('1 comment with this message'));
      await press(t, find.bySemanticsLabel('Review'));
      await settled(t);
      expect(field('About line 41').hitTestable(), findsOneWidget);
      expect(find.text('lib/cache.dart is not in this list'), findsOneWidget);
      expect(draftOf(t).remarks.wanted, isNull);
      expect(t.widget<EditableText>(field('About line 41')).focusNode.hasFocus, isTrue);
      await press(t, find.bySemanticsLabel('Remove'));
      expect(find.textContaining('is not in this list'), findsNothing);
    });

    testWidgets('go with a message, and leave what is written after it', (t) async {
      final s = await opened(t);
      await press(t, number('41'));
      await t.enterText(field('About line 41'), 'too far');
      await settled(t);
      final draft = draftOf(t);
      draft.text.text = 'Look at this.';
      await settled(t);
      final gate = s.gate = Completer<void>();
      s.calls.clear();
      await press(t, find.bySemanticsLabel('Queue'));
      expect(s.calls.single.last, startsWith('Look at this.\n\nOn lib/cache.dart, line 41'));
      draft.text.text = 'And another thing';
      gate.complete();
      s.gate = null;
      await settled(t);
      expect(draft.text.text, 'And another thing');
      expect(draft.remarks.all, isEmpty);
    });

    test('are not forgotten for want of room, as an empty draft is', () {
      final all = Drafts();
      addTearDown(all.dispose);
      final one = all.of('s', 'a')
        ..remarks.begin('p', [const DiffLine(DiffKind.same, 1, 'x')])!.words.text = 'why?';
      for (var i = 0; i < Drafts.most + 5; i++) {
        all.of('s', 'other $i');
      }
      expect(all.of('s', 'a'), same(one));
    });

    testWidgets('stay on the side they began on', (t) async {
      await opened(t, prefs: const Prefs(diffSide: true), size: const Size(1500, 900));
      final was = number('11').first, now = number('11').last;
      final g = await t.startGesture(t.getCenter(now), kind: PointerDeviceKind.mouse);
      await t.pump();
      await g.moveTo(t.getCenter(number('10').first));
      await t.pump();
      await g.moveTo(t.getCenter(number('12').first));
      await t.pump();
      await g.up();
      await settled(t);
      expect(field('About lines 11 to 12'), findsOneWidget);
      await t.enterText(field('About lines 11 to 12'), 'both');
      await snap(t, 'remark-sides');
      await press(t, was);
      await t.enterText(field('About line 11'), 'was');
      await settled(t);
      final all = draftOf(t).remarks.said;
      expect(
        [for (final r in all) (r.side, r.place)],
        [(DiffSide.now, 'lines 11 to 12'), (DiffSide.was, 'line 11')],
      );
    });

    testWidgets('are also on a file that is read', (t) async {
      final s = await opened(t);
      s.contents = {
        'lib/cache.dart': FileText(
          'lib/cache.dart',
          digest: 'f1',
          text: [for (var i = 1; i <= 40; i++) 'line $i'].join('\n'),
        ),
      };
      await press(t, find.bySemanticsLabel('Read lib/cache.dart'));
      Finder line(String n) => find.descendant(of: find.byType(FileReader), matching: find.text(n));
      final g = await t.startGesture(t.getCenter(line('3')), kind: PointerDeviceKind.mouse);
      await t.pump();
      await g.moveTo(t.getCenter(line('5')));
      await t.pump();
      await g.up();
      await settled(t);
      await t.enterText(field('About lines 3 to 5'), 'join these');
      await settled(t);
      await snap(t, 'remark-reader');
      // By the keyboard: its key, the arrows, Enter.
      await press(t, find.bySemanticsLabel('Comment on lines of lib/cache.dart'));
      for (final k in [LogicalKeyboardKey.arrowDown, LogicalKeyboardKey.enter]) {
        await t.sendKeyEvent(k);
        await settled(t);
      }
      expect(field('About line 2'), findsOneWidget);
      final say = find.text('1 comment with this message');
      await press(t, find.bySemanticsLabel('Close lib/cache.dart'));
      expect(say, findsOneWidget);
      await press(t, say);
      await press(t, find.text('Review'));
      await settled(t);
      expect(find.byType(FileReader), findsOneWidget);
      expect(t.widget<EditableText>(field('About lines 3 to 5')).controller.text, 'join these');
    });

    test('are found again by what is in them', () {
      const a = DiffLine(DiffKind.add, 5, 'x'), b = DiffLine(DiffKind.same, 6, '}');
      Remark one(List<DiffLine> l, [DiffSide side = DiffSide.both]) => Remark('p', l, side: side);
      DiffLine at(DiffLine l, int n) => DiffLine(l.kind, n, l.text);
      List<int>? found(Remark r, List<DiffLine> all) => r.among(all)?.map((l) => l.number).toList();
      expect(found(one([a, b]), [at(a, 1), at(b, 2), a, b]), [5, 6], reason: 'where it was');
      expect(found(one([a, b]), [at(b, 1), at(a, 8), at(b, 9)]), [8, 9], reason: 'the only one');
      expect(found(one([a]), [at(a, 1), at(a, 2)]), null, reason: 'which of them?');
      expect(found(one([a, b]), [at(a, 8), at(a, 9)]), null);
      expect(found(one([]), const []), <int>[], reason: 'about the file');
      const gone = DiffLine(DiffKind.remove, 5, 'w');
      expect(found(one([a, b], DiffSide.now), [a, gone, b]), [5, 6], reason: 'of its side');
      expect(found(one([a, b]), [a, gone, b]), null);
      final long = Remark('p', [for (var i = 0; i < 500; i++) DiffLine(DiffKind.same, i + 1, 'y')]);
      expect([long.lines.length, long.more, long.place], [200, 300, 'lines 1 to 500']);
      expect(long.text, contains('(300 more lines)'));
    });

    test('are fifty at most, and those begun without a word go', () {
      final r = Remarks();
      addTearDown(r.dispose);
      TestWidgetsFlutterBinding.ensureInitialized();
      for (var i = 0; i < 60; i++) {
        r.begin('p', [DiffLine(DiffKind.same, 60 - i, '$i')])?.words.text = 'w';
      }
      expect(r.all.length, Remarks.most);
      expect(r.begin('q', const []), isNull);
      r.remove(r.all.first);
      r.begin('q', const []);
      r.begin('a', const []);
      expect([r.all.length, r.all.first.path], [50, 'a']);
      expect(r.all[1].lines.first.number, lessThan(r.all[2].lines.first.number));
    });
  });

  group('finding in the changes', () {
    String diff(String path, String body) => '--- $path\n+++ $path\n$body';
    Changes many({bool whole = true, String word = 'needle'}) => Changes(
      repository: true,
      branch: 'main',
      whole: whole,
      files: [for (var i = 0; i < 40; i++) Changed('lib/f$i.dart', 'changed', digest: 'd$i')],
      diff: [
        for (var i = 0; i < 40; i++)
          i == 33
              ? diff('lib/f33.dart', '@@ -7,2 +7,2 @@\n a\n-old Needle\n+new\n')
              : i == 35
              ? diff('lib/f35.dart', '@@ -1 +1,2 @@\n x\n+a $word here\n')
              : diff('lib/f$i.dart', '@@ -1 +1 @@\n-x\n+y\n'),
      ].join(),
    );
    Future<void> hold(WidgetTester t, LogicalKeyboardKey k) async {
      await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await t.sendKeyEvent(k);
      await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await settled(t);
    }

    testWidgets('goes through all files, opens what it finds, and closes it again', (t) async {
      final s = await changed(t, many());
      final refresh = find.bySemanticsLabel('Refresh');
      // Its key is the conversation's, unless the panel has the keyboard.
      await hold(t, LogicalKeyboardKey.keyF);
      expect(field('Find in the conversation'), findsOneWidget);
      await t.sendKeyEvent(LogicalKeyboardKey.escape);
      await settled(t);
      Focus.of(t.element(find.descendant(of: refresh, matching: find.byType(CustomPaint)).first))
          .requestFocus();
      await settled(t);
      final before = FocusManager.instance.primaryFocus;
      await hold(t, LogicalKeyboardKey.keyF);
      expect(field('Find in the conversation'), findsNothing);
      await t.enterText(field('Find in the changes'), 'needle');
      await settled(t);
      await settled(t);
      expect(find.text('1 of 2 in 2 files'), findsOneWidget);
      // A removed line, in a file that was closed and far down.
      expect(find.textContaining('old Needle', findRichText: true).hitTestable(), findsOneWidget);
      await snap(t, 'find-in-diff');
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      await settled(t);
      expect(find.text('2 of 2 in 2 files'), findsOneWidget);
      expect(
        find.textContaining('a needle here', findRichText: true).hitTestable(),
        findsOneWidget,
      );
      // Looked at again, what is shown is shown still.
      s.now = many(word: 'needle, needle');
      final view = t.widget<ChangesView>(find.byType(ChangesView));
      await view.changes.look();
      await settled(t);
      expect(find.text('2 in 2 files'), findsOneWidget);
      await t.sendKeyEvent(LogicalKeyboardKey.escape);
      await settled(t);
      expect(field('Find in the changes'), findsNothing);
      expect(view.changes.opened, isEmpty, reason: 'nobody else had opened them');
      // What had the keyboard has it again, or, out of sight by now, what it was in.
      final now = FocusManager.instance.primaryFocus!;
      expect(now == before || now.debugLabel == 'the changes', isTrue, reason: '$now');
      await hold(t, LogicalKeyboardKey.keyF);
      expect(field('Find in the changes'), findsOneWidget);
    });

    testWidgets('says what was not searched', (t) async {
      await changed(
        t,
        Changes(
          repository: true,
          files: const [Changed('big.txt', 'changed', digest: 'd')],
          diff: diff('big.txt', '@@ -0,0 +1,700 @@\n${'+needle\n' * 700}'),
        ),
      );
      await press(t, find.bySemanticsLabel('Find in the changes'));
      await t.enterText(field('Find in the changes'), 'needle');
      await settled(t);
      expect(find.text('1 of 600 in 1 file'), findsOneWidget);
      expect(find.text('Not all was searched: 100 more lines are not shown here.'), findsOneWidget);
      await t.enterText(field('Find in the changes'), 'nowhere');
      await settled(t);
      expect(find.text('No results'), findsOneWidget);
    });

    testWidgets('goes through many lines too', (t) async {
      final lines = [for (var i = 0; i < 5000; i++) '+needle $i\n'].join();
      final f = FindInDiff(
        isOpen: (_) => true,
        setOpen: (_, {required open}) {},
        at: (_) => (ScrollController(), 0),
      );
      f.take(
        readDiffs(diff('a', '@@ -0,0 +1,5000 @@\n$lines'), most: 5000),
        whole: true,
        space: true,
      );
      f.begin();
      f.words.text = 'needle 4999';
      await t.pump(const Duration(milliseconds: 200));
      for (var i = 0; i < 100 && !f.any; i++) {
        await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
        await t.pump();
      }
      expect(f.count, '1 of 1 in 1 file');
      f.close();
      f.dispose();
    });

    test('is by the words as they are, a thousand at most', () {
      DiffLine l(String s) => DiffLine(DiffKind.add, 1, s);
      final files = [
        [l('a.*b'), l('axxb')],
        [l('A.*B c')],
      ];
      expect(placesInDiff(files, 'a.*b'), [(0, 0), (1, 0)]);
      expect(placesInDiff(files, '  '), isEmpty);
      expect(placesInDiff([List.filled(5000, l('x'))], 'x').length, mostInDiff);
    });
  });

  for (final (size, scale) in [(const Size(760, 520), 2.0), (const Size(440, 520), 1.0)]) {
    testWidgets('all of it fits ${size.width.round()} wide at $scale', (t) async {
      final s = Asked()
        ..current = working()
        ..connections = const [key]
        ..branches = const [
          Branch('main', current: true),
          Branch('a/branch/with/a/name/that/goes/on/and/on/for/longer/than/anybody/likes'),
          Branch('origin/other', remote: true),
        ]
        ..now = cache;
      addTearDown(s.dispose);
      final p = ValueNotifier(const Prefs());
      addTearDown(p.dispose);
      await mount(
        t,
        PrefsScope(p, child: Shell(s)),
        size: size,
        dpr: 1,
        textScale: scale,
      );
      final toggle = find.bySemanticsLabel(RegExp('^(Show|Hide) the panel'));
      await press(t, toggle.first);
      await press(t, find.bySemanticsLabel('Branch: main'));
      expect(t.takeException(), isNull);
      await snap(t, 'branches-${size.width.round()}');
      await t.sendKeyEvent(LogicalKeyboardKey.escape);
      await settled(t);
      await t.drag(find.byType(ChangesView), const Offset(0, 900));
      await settled(t);
      await press(t, find.bySemanticsLabel('Find in the changes'));
      await t.enterText(field('Find in the changes'), 'fresh');
      await settled(t);
      await settled(t);
      await press(t, find.textContaining('fresh', findRichText: true).last);
      await t.enterText(field('About line 5'), 'why not const?');
      await settled(t);
      expect(t.takeException(), isNull);
      await snap(t, 'remark-${size.width.round()}');
      await t.sendKeyEvent(LogicalKeyboardKey.escape);
      await press(t, toggle.first);
      await press(t, find.text('1 comment with this message'));
      expect(t.takeException(), isNull);
      await snap(t, 'remarks-listed-${size.width.round()}');
    });
  }

  testWidgets('no branch is chosen while git is at work', (t) async {
    final s = await changed(t, cache, set: (s) => s.branches = const [Branch('topic')]);
    await t.enterText(field('Commit message'), 'First');
    await t.enterText(field('New branch'), 'fresh');
    await settled(t);
    final gate = s.gate = Completer<void>();
    s.failsAt = 'commit';
    await press(t, find.text('Commit 1 file'));
    await press(t, find.bySemanticsLabel('Branch: main'));
    await t.tap(find.text('topic'), warnIfMissed: false);
    await settled(t);
    expect(s.calls.where((c) => c.first == 'switch'), isEmpty);
    gate.complete();
    s.gate = null;
    await settled(t);
    await press(t, find.text('topic'));
    expect(s.calls.where((c) => c.first == 'switch').length, 1);
  });

  testWidgets('what is written while git commits is there still', (t) async {
    final s = await changed(t, cache);
    await t.enterText(field('Commit message'), 'First');
    await t.enterText(field('New branch'), 'topic');
    await settled(t);
    final gate = s.gate = Completer<void>();
    s.failsAt = 'commit';
    await press(t, find.text('Commit 1 file'));
    await t.enterText(field('Commit message'), 'The next one');
    gate.complete();
    s.gate = null;
    await settled(t);
    expect(s.calls.where((c) => c.first == 'commit').single, contains('First'));
    String said(String l) => t.widget<EditableText>(field(l)).controller.text;
    expect((said('Commit message'), said('New branch')), ('The next one', ''));
  });

  testWidgets('a folder that only holds a repository: all is done in the one shown', (t) async {
    final s = await changed(
      t,
      const Changes(
        repository: true,
        branch: 'main',
        files: [Changed('a.txt', 'changed', digest: 'd1')],
        repositories: ['app'],
        shown: 'app',
        remote: 'origin',
        ahead: 1,
      ),
    );
    s.calls.clear();
    await press(t, find.bySemanticsLabel('Pull'));
    await press(t, find.bySemanticsLabel('Compare: since the last commit'));
    expect(s.calls, contains(equals(['branches', 'app'])));
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    // Asked for again each time: one may have been made since.
    s.branches = const [Branch('later')];
    await press(t, find.bySemanticsLabel('Compare: since the last commit'));
    expect(find.text('Since later'), findsOneWidget);
    expect(find.text('Since topic'), findsNothing);
  });
}
